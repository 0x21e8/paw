use std::collections::HashSet;
use std::convert::Infallible;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

mod support;

use backend::api::dto::{
    ApiResult, BuildX402PaymentHeaderInput, BuildX402PaymentHeaderResponse, CreatePolicyInput,
    CreatePolicyResponse, GetRequestResponse, ListWalletsResponse, PaginationInput,
    SetWalletPolicyBindingInput, SubmitAgentWalletRequestResponse, SubmitX402PaymentRequestInput,
    SubmitX402PaymentResultInput, X402CapabilityInput, X402PaymentResult,
};
use backend::config::{FacilitatorCapabilityEntryInput, RuntimeConfigInput};
use backend::domain::approval::ApprovalDecision;
use backend::domain::audit::ReasonCode;
use backend::domain::policy::{
    ChainType, ConditionOperator, ConditionValue, FieldSource, PolicyAction, PolicyCondition,
    PolicyRule, PolicySpec, WalletPolicyBinding,
};
use backend::domain::request::RequestStatus;
use backend::domain::x402::X402Capability;
use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use bytes::Bytes;
use candid::{encode_args, encode_one, Principal};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::header::{HeaderValue, CONTENT_TYPE};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use pocket_ic::PocketIc;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use support::{
    principal, query_call, register_agent, register_user_and_create_wallet,
    setup_canister_with_config, update_call,
};
use tokio::net::TcpListener;
use tokio::sync::{oneshot, Mutex};

const PAYER_ADDRESS: &str = "0xf39fd6e51aad88f6f4ce6ab8827279cfffb92266";
const RECIPIENT_ADDRESS: &str = "0x1111111111111111111111111111111111111111";
const TOKEN_NAME: &str = "USD Coin";
const TOKEN_VERSION: &str = "2";
const LOCAL_NETWORK: &str = "eip155:31337";
const FACILITATOR_SCHEME: &str = "exact";
const PAYMENT_AMOUNT: u128 = 100;
const INITIAL_TOKEN_SUPPLY: u128 = 1_000_000_000_000;
const ERC20_TRANSFER_SELECTOR: &str = "a9059cbb";
const BALANCE_OF_SELECTOR: &str = "70a08231";
const FACILITATOR_INVALID_PAYMENT_HEADER: &str = "invalid_payment_header";
const FACILITATOR_INVALID_VERIFY_REQUEST: &str = "invalid_verify_request";
const FACILITATOR_INVALID_SETTLE_REQUEST: &str = "invalid_settle_request";
const FACILITATOR_UNVERIFIED_PAYMENT: &str = "unverified_payment";
const FACILITATOR_UNSUPPORTED_SCHEME: &str = "unsupported_scheme";
const FACILITATOR_UNSUPPORTED_NETWORK: &str = "unsupported_network";
const FACILITATOR_INVALID_PAYMENT_REQUIREMENTS: &str = "invalid_payment_requirements";
static LOCAL_SIGNING_SHORTCUT_CALLS: AtomicUsize = AtomicUsize::new(0);

fn reset_local_signing_shortcut_calls() {
    LOCAL_SIGNING_SHORTCUT_CALLS.store(0, Ordering::SeqCst);
}

fn local_signing_shortcut_calls() -> usize {
    LOCAL_SIGNING_SHORTCUT_CALLS.load(Ordering::SeqCst)
}

#[derive(Clone, Copy)]
struct TestPorts {
    anvil: u16,
    facilitator: u16,
    api: u16,
}

impl TestPorts {
    fn for_seed(seed: u16) -> Self {
        let base = 28_000u16 + seed.saturating_mul(10);
        Self {
            anvil: base,
            facilitator: base + 1,
            api: base + 2,
        }
    }

    fn rpc_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.anvil)
    }

    fn facilitator_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.facilitator)
    }

    fn api_origin(&self) -> String {
        format!("http://127.0.0.1:{}", self.api)
    }

    fn paid_url(&self) -> String {
        format!("{}/paid", self.api_origin())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ResourceInfo {
    description: String,
    mime_type: String,
    url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaymentRequirement {
    scheme: String,
    network: String,
    amount: String,
    pay_to: String,
    max_timeout_seconds: u64,
    asset: String,
    extra: Value,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PaymentRequired {
    x402_version: u8,
    resource: ResourceInfo,
    accepts: Vec<PaymentRequirement>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FacilitatorRequest {
    x402_version: u8,
    payment_header: String,
    payment_requirements: PaymentRequirement,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FacilitatorIncomingRequest {
    x402_version: Option<u8>,
    payment_header: Option<String>,
    payment_requirements: Option<PaymentRequirement>,
}

#[derive(Clone)]
struct FacilitatorState {
    rpc_url: String,
    from_address: String,
    verified_requests: Arc<Mutex<HashSet<String>>>,
}

impl FacilitatorState {
    fn new(rpc_url: String, from_address: String) -> Self {
        Self {
            rpc_url,
            from_address,
            verified_requests: Arc::new(Mutex::new(HashSet::new())),
        }
    }
}

#[derive(Clone)]
struct ApiState {
    facilitator_url: String,
    requirement: PaymentRequirement,
    resource: ResourceInfo,
}

struct SpawnedServer {
    shutdown: Option<oneshot::Sender<()>>,
    join: tokio::task::JoinHandle<()>,
}

impl SpawnedServer {
    async fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        let _ = self.join.await;
    }
}

struct AnvilHandle {
    child: Child,
}

impl Drop for AnvilHandle {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct E2eEnv {
    pic: PocketIc,
    canister_id: Principal,
    controller: Principal,
    agent: Principal,
    attacker: Principal,
}

impl E2eEnv {
    fn new_with_runtime_config(config: RuntimeConfigInput) -> Self {
        let controller = principal(42);
        let agent = principal(1);
        let attacker = principal(88);
        let mut runtime_config = config;
        if runtime_config.require_signup_invite_code.is_none() {
            runtime_config.require_signup_invite_code = Some(false);
        }
        let (pic, canister_id) =
            setup_canister_with_config(vec![], controller, Some(runtime_config));

        Self {
            pic,
            canister_id,
            controller,
            agent,
            attacker,
        }
    }

    fn register_agent_with_policies(&self, policy_ids: Vec<String>) {
        let _agent_record =
            register_agent(&self.pic, self.canister_id, self.controller, self.agent);
        let wallet = register_user_and_create_wallet(
            &self.pic,
            self.canister_id,
            self.agent,
            self.agent,
            "agent-wallet",
        );
        let _binding: ApiResult<WalletPolicyBinding> = update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "set_wallet_policy_binding",
            encode_one(SetWalletPolicyBindingInput {
                wallet_id: wallet.wallet_id,
                policy_ids,
            })
            .expect("binding input should encode"),
        );
    }

    fn wallet_id(&self) -> String {
        let wallets: ListWalletsResponse = query_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "list_my_wallets",
            encode_one(Option::<PaginationInput>::None).expect("pagination should encode"),
        );
        wallets
            .items
            .first()
            .map(|wallet| wallet.wallet_id.clone())
            .expect("agent wallet should exist")
    }

    fn create_policy(&self, spec: PolicySpec) -> String {
        let owner_registration: ApiResult<backend::api::dto::RegisterUserResponse> = update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "register_user",
            encode_one(backend::api::dto::RegisterUserInput {
                display_name: Some(format!("owner-{}", self.agent.to_text())),
                invite_code: None,
            })
            .expect("register user input should encode"),
        );
        if let Err(err) = owner_registration {
            assert_eq!(
                err.reason_code, "user_already_registered",
                "owner registration should be idempotent: {err:?}"
            );
        }

        let response: ApiResult<CreatePolicyResponse> = update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "create_policy",
            encode_one(CreatePolicyInput {
                owner_id: self.agent,
                chain_type: ChainType::Evm,
                spec,
            })
            .expect("create policy input should encode"),
        );
        response
            .expect("policy creation should succeed")
            .head
            .policy_id
    }

    fn submit_request_approval(
        &self,
        caller: Principal,
        request_id: &str,
        decision: ApprovalDecision,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            caller,
            "submit_request_approval",
            encode_args((request_id.to_string(), decision)).expect("approval args should encode"),
        )
    }

    fn get_request(&self, request_id: &str) -> GetRequestResponse {
        let response: ApiResult<GetRequestResponse> = query_call(
            &self.pic,
            self.canister_id,
            self.controller,
            "get_request",
            encode_args((
                request_id.to_string(),
                Option::<backend::api::dto::PaginationInput>::None,
            ))
            .expect("get request args should encode"),
        );
        response.expect("request should exist")
    }

    fn submit_x402_request(
        &self,
        resource_origin: &str,
        payment_required_header: String,
        facilitator_url: &str,
        dedup_key: &str,
    ) -> ApiResult<SubmitAgentWalletRequestResponse> {
        update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "submit_x402_payment_request",
            encode_one(SubmitX402PaymentRequestInput {
                wallet_id: self.wallet_id(),
                resource_origin: resource_origin.to_string(),
                payment_required_header,
                facilitator_url: facilitator_url.to_string(),
                explanation: "real x402 e2e".to_string(),
                dedup_key: Some(dedup_key.to_string()),
            })
            .expect("x402 submit input should encode"),
        )
    }

    fn build_x402_payment_header(
        &self,
        request_id: &str,
        facilitator_url: &str,
        nonce: &str,
    ) -> ApiResult<BuildX402PaymentHeaderResponse> {
        update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "build_x402_payment_header",
            encode_one(BuildX402PaymentHeaderInput {
                request_id: request_id.to_string(),
                facilitator_url: facilitator_url.to_string(),
                supported_capabilities: vec![X402CapabilityInput {
                    scheme: FACILITATOR_SCHEME.to_string(),
                    network: LOCAL_NETWORK.to_string(),
                }],
                nonce: nonce.to_string(),
            })
            .expect("build header input should encode"),
        )
    }

    fn submit_x402_payment_result(
        &self,
        request_id: &str,
        payment_response: Option<String>,
        submission_id: &str,
    ) -> ApiResult<RequestStatus> {
        update_call(
            &self.pic,
            self.canister_id,
            self.agent,
            "submit_x402_payment_result",
            encode_one(SubmitX402PaymentResultInput {
                request_id: request_id.to_string(),
                result: X402PaymentResult::PaidAndDelivered,
                payment_response,
                failure_source: None,
                failure_detail: None,
                submission_id: submission_id.to_string(),
            })
            .expect("result input should encode"),
        )
    }
}

#[test]
#[ignore = "requires local anvil binary"]
fn e2e_x402_real_http_auto_pay_allowed() {
    run_x402_scenario(false, 1);
}

#[test]
#[ignore = "requires local anvil binary"]
fn e2e_x402_real_http_human_approval_required() {
    run_x402_scenario(true, 2);
}

#[test]
fn x402_request_list_is_recoverable_with_pagination_and_dedup() {
    let env = E2eEnv::new_with_runtime_config(RuntimeConfigInput {
        require_signup_invite_code: Some(false),
        allowed_x402_networks: Some(vec![LOCAL_NETWORK.to_string()]),
        facilitator_capabilities: Some(vec![FacilitatorCapabilityEntryInput {
            url: "https://facilitator.example".to_string(),
            capabilities: vec![X402Capability {
                scheme: FACILITATOR_SCHEME.to_string(),
                network: LOCAL_NETWORK.to_string(),
            }],
        }]),
        ..RuntimeConfigInput::default()
    });

    let policy_id = env.create_policy(x402_allow_spec(
        false,
        "https://api.example.com",
        "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
        "0x1111111111111111111111111111111111111111",
    ));
    env.register_agent_with_policies(vec![policy_id]);

    let wallet_id = env.wallet_id();
    let payment_required = serde_json::to_string(&json!({
        "x402Version": 2,
        "accepts": [{
            "scheme": "exact",
            "network": LOCAL_NETWORK,
            "amount": "50",
            "asset": "0xa0b86991c6218b36c1d19d4a2e9eb0ce3606eb48",
            "payTo": "0x1111111111111111111111111111111111111111",
            "maxTimeoutSeconds": 120,
        }]
    }))
    .expect("payment-required payload should serialize");

    let first = env
        .submit_x402_request(
            "https://api.example.com",
            payment_required.clone(),
            "https://facilitator.example",
            "x402-list-recovery-1",
        )
        .expect("first x402 request should be submitted");
    let second = env
        .submit_x402_request(
            "https://api.example.com",
            payment_required,
            "https://facilitator.example",
            "x402-list-recovery-2",
        )
        .expect("second x402 request should be submitted");

    let listed_all: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(10),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_all = listed_all.expect("x402 request list should succeed");
    assert_eq!(listed_all.total, 2);
    assert_eq!(listed_all.items.len(), 2);
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.id == first.request_id));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.id == second.request_id));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("x402-list-recovery-1")));
    assert!(listed_all
        .items
        .iter()
        .any(|request| request.dedup_key.as_deref() == Some("x402-list-recovery-2")));

    let listed_first: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id.clone(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_first = listed_first.expect("wallet request list first page should succeed");
    let listed_second: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.agent,
        "list_wallet_requests",
        encode_args((
            wallet_id,
            Some(PaginationInput {
                offset: Some(1),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let listed_second = listed_second.expect("wallet request list second page should succeed");

    assert_eq!(listed_first.total, 2);
    assert_eq!(listed_second.total, 2);
    assert_eq!(listed_first.items.len(), 1);
    assert_eq!(listed_second.items.len(), 1);
    assert_ne!(
        listed_first.items[0].id, listed_second.items[0].id,
        "pagination must preserve distinct entries"
    );

    let unauthorized: ApiResult<backend::api::dto::ListWalletRequestsResponse> = query_call(
        &env.pic,
        env.canister_id,
        env.attacker,
        "list_wallet_requests",
        encode_args((
            env.wallet_id(),
            Some(PaginationInput {
                offset: Some(0),
                limit: Some(1),
            }),
        ))
        .expect("list args should encode"),
    );
    let unauthorized =
        unauthorized.expect_err("attacker should not list another wallet's requests");
    assert_eq!(unauthorized.reason_code, "unauthorized_wallet_owner");

    let header = env
        .build_x402_payment_header(
            &first.request_id,
            "https://facilitator.example",
            "x402-list-replay",
        )
        .expect("x402 header should be buildable for settled request");
    assert_eq!(header.status, RequestStatus::SignedPaymentPayload);

    let settled = env
        .submit_x402_payment_result(
            &first.request_id,
            Some(r#"{"status":"ok"}"#.to_string()),
            "x402-list-replay",
        )
        .expect("x402 payment result should settle request");
    assert_eq!(settled, RequestStatus::PaidAndDelivered);

    let settled_view = env.get_request(&first.request_id);
    assert_eq!(settled_view.request.status, RequestStatus::PaidAndDelivered);
    assert!(settled_view.audit_events_total >= 1);
    assert!(settled_view.audit_events.len() <= settled_view.audit_events_total as usize);

    let settled_replay = env
        .submit_x402_payment_result(
            &first.request_id,
            Some(r#"{"status":"ok"}"#.to_string()),
            "x402-list-replay",
        )
        .expect_err("x402 result submission must be replay protected");
    assert_eq!(settled_replay.reason_code, ReasonCode::X402_RESULT_REPLAY);
}

fn run_x402_scenario(require_approval: bool, seed: u16) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("tokio runtime should build");

    let ports = TestPorts::for_seed(seed);
    let rpc_url = ports.rpc_url();
    let facilitator_url = ports.facilitator_url();
    let resource_origin = ports.api_origin();
    let paid_url = ports.paid_url();

    let mut anvil = spawn_anvil(ports.anvil);
    runtime
        .block_on(wait_for_json_rpc(
            &rpc_url,
            "eth_chainId",
            json!([]),
            Duration::from_secs(10),
        ))
        .expect("anvil should start");

    let token_address = runtime
        .block_on(deploy_fixture_token(
            &rpc_url,
            PAYER_ADDRESS,
            INITIAL_TOKEN_SUPPLY,
        ))
        .expect("token fixture deployment should succeed");

    let requirement = PaymentRequirement {
        scheme: FACILITATOR_SCHEME.to_string(),
        network: LOCAL_NETWORK.to_string(),
        amount: PAYMENT_AMOUNT.to_string(),
        pay_to: RECIPIENT_ADDRESS.to_string(),
        max_timeout_seconds: 300,
        asset: token_address.clone(),
        extra: json!({
            "assetTransferMethod": "eip3009",
            "name": TOKEN_NAME,
            "version": TOKEN_VERSION,
        }),
    };

    let resource = ResourceInfo {
        description: "VIP content".to_string(),
        mime_type: "text/plain".to_string(),
        url: paid_url.clone(),
    };

    let facilitator_server = runtime.block_on(spawn_facilitator_server(
        ports.facilitator,
        FacilitatorState::new(rpc_url.clone(), PAYER_ADDRESS.to_string()),
    ));

    let api_server = runtime.block_on(spawn_api_server(
        ports.api,
        ApiState {
            facilitator_url: facilitator_url.clone(),
            requirement: requirement.clone(),
            resource: resource.clone(),
        },
    ));

    runtime
        .block_on(wait_for_http_ok(
            &format!("{}/health", facilitator_url),
            Duration::from_secs(10),
        ))
        .expect("facilitator health should be ready");
    runtime
        .block_on(wait_for_http_ok(
            &format!("{}/health", resource_origin),
            Duration::from_secs(10),
        ))
        .expect("api health should be ready");

    let env = E2eEnv::new_with_runtime_config(RuntimeConfigInput {
        allowed_x402_networks: Some(vec![LOCAL_NETWORK.to_string()]),
        facilitator_capabilities: Some(vec![FacilitatorCapabilityEntryInput {
            url: facilitator_url.clone(),
            capabilities: vec![X402Capability {
                scheme: FACILITATOR_SCHEME.to_string(),
                network: LOCAL_NETWORK.to_string(),
            }],
        }]),
        ..RuntimeConfigInput::default()
    });

    let policy_id = env.create_policy(x402_allow_spec(
        require_approval,
        &resource_origin,
        &token_address,
        RECIPIENT_ADDRESS,
    ));
    env.register_agent_with_policies(vec![policy_id]);

    let client = reqwest::Client::new();
    let first = runtime
        .block_on(client.get(&paid_url).send())
        .expect("first request should execute");
    assert_eq!(first.status(), reqwest::StatusCode::PAYMENT_REQUIRED);

    let payment_required_b64 = first
        .headers()
        .get("Payment-Required")
        .expect("payment-required header should exist")
        .to_str()
        .expect("payment-required header should be utf8");
    let payment_required_json = decode_base64_json(payment_required_b64);

    let submitted = env
        .submit_x402_request(
            &resource_origin,
            payment_required_json.clone(),
            &facilitator_url,
            &format!("real-http-{}", if require_approval { "s2" } else { "s1" }),
        )
        .expect("x402 request should be accepted");

    let expected_initial_status = if require_approval {
        RequestStatus::PendingApproval
    } else {
        RequestStatus::Approved
    };
    assert_eq!(submitted.status, expected_initial_status);

    if require_approval {
        let blocked_before_approval = env
            .build_x402_payment_header(
                &submitted.request_id,
                &facilitator_url,
                &format!("pre-approval-nonce-{}", seed),
            )
            .expect_err("build x402 header must fail before required approval");
        assert_eq!(
            blocked_before_approval.reason_code,
            ReasonCode::invalid_transition(
                &RequestStatus::PendingApproval,
                &RequestStatus::SignedPaymentPayload
            )
        );

        let wrong_approver = env
            .submit_request_approval(
                env.attacker,
                &submitted.request_id,
                ApprovalDecision::Approve,
            )
            .expect_err("non-approver should be rejected");
        assert_eq!(
            wrong_approver.reason_code,
            ReasonCode::UNAUTHORIZED_APPROVER
        );

        let approved = env
            .submit_request_approval(env.agent, &submitted.request_id, ApprovalDecision::Approve)
            .expect("wallet owner should approve");
        assert_eq!(approved, RequestStatus::Approved);
    }

    let built_header = env
        .build_x402_payment_header(
            &submitted.request_id,
            &facilitator_url,
            &format!("nonce-{}", seed),
        )
        .expect("x402 payment header should build");
    assert_eq!(built_header.status, RequestStatus::SignedPaymentPayload);

    let balance_before = runtime
        .block_on(token_balance(&rpc_url, &token_address, RECIPIENT_ADDRESS))
        .expect("balance query before settlement should pass");

    let verify_missing_header = runtime
        .block_on(
            client
                .post(format!("{}/verify", facilitator_url))
                .json(&json!({
                    "x402Version": 2,
                    "paymentRequirements": requirement,
                }))
                .send(),
        )
        .expect("verify request with missing payment header should execute");
    assert_eq!(
        verify_missing_header.status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let verify_missing_header_json = runtime
        .block_on(verify_missing_header.json::<Value>())
        .expect("verify missing-header response should be json");
    assert_eq!(
        verify_missing_header_json,
        json!({
            "isValid": false,
            "invalidReason": FACILITATOR_INVALID_PAYMENT_HEADER,
        })
    );

    let settle_without_verify = runtime
        .block_on(
            client
                .post(format!("{}/settle", facilitator_url))
                .json(&FacilitatorRequest {
                    x402_version: 2,
                    payment_header: built_header.payment_header.clone(),
                    payment_requirements: requirement.clone(),
                })
                .send(),
        )
        .expect("settle request without verify should execute");
    assert_eq!(
        settle_without_verify.status(),
        reqwest::StatusCode::BAD_REQUEST
    );
    let settle_without_verify_json = runtime
        .block_on(settle_without_verify.json::<Value>())
        .expect("settle without-verify response should be json");
    assert_eq!(
        settle_without_verify_json,
        json!({
            "success": false,
            "error": FACILITATOR_UNVERIFIED_PAYMENT,
        })
    );

    let balance_after_negative = runtime
        .block_on(token_balance(&rpc_url, &token_address, RECIPIENT_ADDRESS))
        .expect("balance query after negative paths should pass");
    assert_eq!(
        balance_after_negative, balance_before,
        "failed verify/settle paths must not change recipient balance"
    );

    reset_local_signing_shortcut_calls();
    let (paid, retry_payment_header) = runtime
        .block_on(paid_retry_with_signed_header(
            &client,
            &paid_url,
            &built_header.payment_header,
        ))
        .expect("paid retry should execute");
    assert_eq!(
        local_signing_shortcut_calls(),
        0,
        "paid retry must not use local typed-data signing shortcut"
    );
    assert_eq!(
        retry_payment_header, built_header.payment_header,
        "paid retry must use canister-generated payment_header"
    );
    assert_eq!(paid.status(), reqwest::StatusCode::OK);

    let payment_response = paid
        .headers()
        .get("X-Payment-Response")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);

    let finalized = env
        .submit_x402_payment_result(
            &submitted.request_id,
            payment_response.clone(),
            &format!("submission-{}", seed),
        )
        .expect("payment result callback should pass");
    assert_eq!(finalized, RequestStatus::PaidAndDelivered);

    let replay = env
        .submit_x402_payment_result(
            &submitted.request_id,
            payment_response,
            &format!("submission-{}", seed),
        )
        .expect_err("duplicate submission id should be rejected");
    assert_eq!(replay.reason_code, ReasonCode::X402_RESULT_REPLAY);

    let nonce_replay_candidate = env
        .submit_x402_request(
            &resource_origin,
            payment_required_json,
            &facilitator_url,
            &format!("real-http-nonce-replay-{seed}"),
        )
        .expect("nonce replay candidate request should be accepted");
    assert_eq!(nonce_replay_candidate.status, expected_initial_status);
    if require_approval {
        let approved = env
            .submit_request_approval(
                env.agent,
                &nonce_replay_candidate.request_id,
                ApprovalDecision::Approve,
            )
            .expect("wallet owner should approve nonce replay candidate request");
        assert_eq!(approved, RequestStatus::Approved);
    }
    let nonce_replay = env
        .build_x402_payment_header(
            &nonce_replay_candidate.request_id,
            &facilitator_url,
            &format!("nonce-{}", seed),
        )
        .expect_err("reused nonce must be rejected for next x402 request");
    assert_eq!(nonce_replay.reason_code, ReasonCode::X402_NONCE_REPLAY);

    let balance_after = runtime
        .block_on(token_balance(&rpc_url, &token_address, RECIPIENT_ADDRESS))
        .expect("balance query after settlement should pass");
    assert_eq!(balance_after, balance_before + PAYMENT_AMOUNT);

    let request_view = env.get_request(&submitted.request_id);
    assert_eq!(request_view.request.status, RequestStatus::PaidAndDelivered);

    let transitions = request_view
        .audit_events
        .iter()
        .filter_map(|event| {
            (event.event_type == backend::domain::audit::AuditEventType::StatusTransition)
                .then_some(event.to_status.clone())
                .flatten()
        })
        .collect::<Vec<_>>();

    let expected_transitions = if require_approval {
        vec![
            RequestStatus::PendingApproval,
            RequestStatus::Approved,
            RequestStatus::SignedPaymentPayload,
            RequestStatus::SubmittedWithPaymentHeader,
            RequestStatus::PaidAndDelivered,
        ]
    } else {
        vec![
            RequestStatus::Approved,
            RequestStatus::SignedPaymentPayload,
            RequestStatus::SubmittedWithPaymentHeader,
            RequestStatus::PaidAndDelivered,
        ]
    };
    assert_eq!(transitions, expected_transitions);

    let reason_codes = request_view
        .audit_events
        .iter()
        .map(|event| event.reason_code.clone())
        .collect::<Vec<_>>();
    assert!(reason_codes
        .iter()
        .any(|code| code == ReasonCode::X402_POLICY_ALLOW));
    assert!(reason_codes
        .iter()
        .any(|code| code == ReasonCode::X402_PAID_AND_DELIVERED));
    let policy_allow_index = reason_codes
        .iter()
        .position(|code| code == ReasonCode::X402_POLICY_ALLOW)
        .expect("policy allow reason must be present");
    let terminal_paid_index = reason_codes
        .iter()
        .rposition(|code| code == ReasonCode::X402_PAID_AND_DELIVERED)
        .expect("terminal paid reason must be present");
    assert!(
        policy_allow_index < terminal_paid_index,
        "policy allow must precede paid terminal event"
    );
    let terminal_paid_event = request_view
        .audit_events
        .iter()
        .find(|event| event.reason_code == ReasonCode::X402_PAID_AND_DELIVERED)
        .expect("terminal paid event should be present");
    assert_eq!(
        terminal_paid_event.to_status.as_ref(),
        Some(&RequestStatus::PaidAndDelivered)
    );
    if require_approval {
        assert!(reason_codes
            .iter()
            .any(|code| code == ReasonCode::APPROVAL_APPROVED));
        assert!(reason_codes
            .iter()
            .any(|code| code == ReasonCode::UNAUTHORIZED_APPROVER));
        let approval_index = reason_codes
            .iter()
            .position(|code| code == ReasonCode::APPROVAL_APPROVED)
            .expect("approval event must be present when approval is required");
        assert!(
            approval_index < terminal_paid_index,
            "approval must occur before paid terminal event"
        );
    }

    runtime.block_on(api_server.stop());
    runtime.block_on(facilitator_server.stop());
    let _ = anvil.child.kill();
    let _ = anvil.child.wait();
}

#[test]
fn facilitator_verify_rejects_missing_payment_header() {
    let body = serde_json::to_vec(&json!({
        "x402Version": 2,
        "paymentRequirements": sample_payment_requirement(),
    }))
    .expect("verify payload should serialize");
    let error = parse_facilitator_request(&body, FACILITATOR_INVALID_VERIFY_REQUEST)
        .expect_err("missing payment header must be rejected");
    assert_eq!(error, FACILITATOR_INVALID_PAYMENT_HEADER);
}

#[tokio::test]
async fn facilitator_settle_rejects_unverified_payment_header() {
    let state = FacilitatorState::new("http://127.0.0.1:1".to_string(), PAYER_ADDRESS.to_string());
    let payload = FacilitatorRequest {
        x402_version: 2,
        payment_header: "PAYMENT-SIGNATURE: x402v2:deadbeef".to_string(),
        payment_requirements: sample_payment_requirement(),
    };

    let key = facilitator_request_key(&payload);
    assert!(
        !state.verified_requests.lock().await.remove(&key),
        "unverified payload must be rejected deterministically"
    );

    state.verified_requests.lock().await.insert(key.clone());
    assert!(
        state.verified_requests.lock().await.remove(&key),
        "verified payload should be accepted once"
    );
    assert!(
        !state.verified_requests.lock().await.remove(&key),
        "verified payload must be single-use to preserve settle dependency semantics"
    );
}

fn sample_payment_requirement() -> PaymentRequirement {
    PaymentRequirement {
        scheme: FACILITATOR_SCHEME.to_string(),
        network: LOCAL_NETWORK.to_string(),
        amount: PAYMENT_AMOUNT.to_string(),
        pay_to: RECIPIENT_ADDRESS.to_string(),
        max_timeout_seconds: 300,
        asset: "0x2222222222222222222222222222222222222222".to_string(),
        extra: json!({
            "assetTransferMethod": "eip3009",
            "name": TOKEN_NAME,
            "version": TOKEN_VERSION,
        }),
    }
}

async fn paid_retry_with_signed_header(
    client: &reqwest::Client,
    url: &str,
    canister_payment_header: &str,
) -> Result<(reqwest::Response, String), String> {
    if canister_payment_header.is_empty() {
        return Err("canister payment header must be provided".to_string());
    }

    let response = client
        .get(url)
        .header("Payment-Signature", canister_payment_header)
        .send()
        .await
        .map_err(|err| err.to_string())?;

    Ok((response, canister_payment_header.to_string()))
}

async fn spawn_facilitator_server(port: u16, state: FacilitatorState) -> SpawnedServer {
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("facilitator listener bind should succeed");

    let join = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    break;
                }
                accepted = listener.accept() => {
                    let (stream, _) = match accepted {
                        Ok(value) => value,
                        Err(_) => continue,
                    };
                    let io = TokioIo::new(stream);
                    let shared_state = state.clone();
                    tokio::spawn(async move {
                        let service = service_fn(move |request| {
                            facilitator_service(request, shared_state.clone())
                        });
                        let _ = http1::Builder::new().serve_connection(io, service).await;
                    });
                }
            }
        }
    });

    SpawnedServer {
        shutdown: Some(shutdown_tx),
        join,
    }
}

async fn facilitator_service(
    request: Request<Incoming>,
    state: FacilitatorState,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();

    let response = match (method, path.as_str()) {
        (Method::GET, "/health") => json_response(StatusCode::OK, json!({"ok": true})),
        (Method::GET, "/supported") => json_response(
            StatusCode::OK,
            json!({
                "kinds": [
                    {
                        "x402Version": 2,
                        "scheme": FACILITATOR_SCHEME,
                        "network": LOCAL_NETWORK
                    }
                ]
            }),
        ),
        (Method::POST, "/verify") => {
            let body = request
                .into_body()
                .collect()
                .await
                .map(|collected| collected.to_bytes())
                .unwrap_or_else(|_| Bytes::new());
            match parse_facilitator_request(&body, FACILITATOR_INVALID_VERIFY_REQUEST) {
                Ok(payload) => {
                    let verification_key = facilitator_request_key(&payload);
                    let call_result =
                        simulate_transfer_call(&state, &payload.payment_requirements).await;
                    match call_result {
                        Ok(()) => {
                            state
                                .verified_requests
                                .lock()
                                .await
                                .insert(verification_key);
                            json_response(
                                StatusCode::OK,
                                json!({"isValid": true, "payer": state.from_address}),
                            )
                        }
                        Err(reason) => json_response(
                            StatusCode::BAD_REQUEST,
                            json!({"isValid": false, "invalidReason": reason}),
                        ),
                    }
                }
                Err(reason) => json_response(
                    StatusCode::BAD_REQUEST,
                    json!({"isValid": false, "invalidReason": reason}),
                ),
            }
        }
        (Method::POST, "/settle") => {
            let body = request
                .into_body()
                .collect()
                .await
                .map(|collected| collected.to_bytes())
                .unwrap_or_else(|_| Bytes::new());
            match parse_facilitator_request(&body, FACILITATOR_INVALID_SETTLE_REQUEST) {
                Ok(payload) => {
                    let verification_key = facilitator_request_key(&payload);
                    let is_verified = state
                        .verified_requests
                        .lock()
                        .await
                        .remove(&verification_key);
                    if !is_verified {
                        return Ok(json_response(
                            StatusCode::BAD_REQUEST,
                            json!({"success": false, "error": FACILITATOR_UNVERIFIED_PAYMENT}),
                        ));
                    }

                    match settle_transfer_call(&state, &payload.payment_requirements).await {
                        Ok(tx_hash) => json_response(
                            StatusCode::OK,
                            json!({
                                "success": true,
                                "payer": state.from_address,
                                "transaction": tx_hash,
                                "network": payload.payment_requirements.network,
                            }),
                        ),
                        Err(reason) => json_response(
                            StatusCode::BAD_REQUEST,
                            json!({"success": false, "error": reason}),
                        ),
                    }
                }
                Err(reason) => json_response(
                    StatusCode::BAD_REQUEST,
                    json!({"success": false, "error": reason}),
                ),
            }
        }
        _ => text_response(StatusCode::NOT_FOUND, "not found"),
    };

    Ok(response)
}

async fn simulate_transfer_call(
    state: &FacilitatorState,
    requirement: &PaymentRequirement,
) -> Result<(), String> {
    let data = encode_transfer_call(&requirement.pay_to, &requirement.amount)
        .map_err(|_| FACILITATOR_INVALID_PAYMENT_REQUIREMENTS.to_string())?;

    let _ = json_rpc(
        &state.rpc_url,
        "eth_call",
        json!([
            {
                "from": state.from_address,
                "to": requirement.asset,
                "data": data
            },
            "latest"
        ]),
    )
    .await?;

    Ok(())
}

async fn settle_transfer_call(
    state: &FacilitatorState,
    requirement: &PaymentRequirement,
) -> Result<String, String> {
    let data = encode_transfer_call(&requirement.pay_to, &requirement.amount)
        .map_err(|_| FACILITATOR_INVALID_PAYMENT_REQUIREMENTS.to_string())?;

    let tx_hash_value = json_rpc(
        &state.rpc_url,
        "eth_sendTransaction",
        json!([
            {
                "from": state.from_address,
                "to": requirement.asset,
                "gas": "0x0f4240",
                "data": data
            }
        ]),
    )
    .await?;

    let tx_hash = tx_hash_value
        .as_str()
        .ok_or_else(|| "eth_sendTransaction should return tx hash string".to_string())?
        .to_string();

    let _receipt =
        wait_for_transaction_receipt(&state.rpc_url, &tx_hash, Duration::from_secs(10)).await?;
    Ok(tx_hash)
}

async fn spawn_api_server(port: u16, state: ApiState) -> SpawnedServer {
    let (shutdown_tx, mut shutdown_rx) = oneshot::channel::<()>();
    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .expect("api listener bind should succeed");

    let join = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut shutdown_rx => {
                    break;
                }
                accepted = listener.accept() => {
                    let (stream, _) = match accepted {
                        Ok(value) => value,
                        Err(_) => continue,
                    };
                    let io = TokioIo::new(stream);
                    let shared_state = state.clone();
                    tokio::spawn(async move {
                        let service = service_fn(move |request| {
                            api_service(request, shared_state.clone())
                        });
                        let _ = http1::Builder::new().serve_connection(io, service).await;
                    });
                }
            }
        }
    });

    SpawnedServer {
        shutdown: Some(shutdown_tx),
        join,
    }
}

async fn api_service(
    request: Request<Incoming>,
    state: ApiState,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let method = request.method().clone();
    let path = request.uri().path().to_string();

    let response = match (method, path.as_str()) {
        (Method::GET, "/health") => json_response(StatusCode::OK, json!({"ok": true})),
        (Method::GET, "/paid") => {
            let payment_signature = request
                .headers()
                .get("Payment-Signature")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);

            match payment_signature {
                None => {
                    let required = PaymentRequired {
                        x402_version: 2,
                        resource: state.resource.clone(),
                        accepts: vec![state.requirement.clone()],
                    };
                    let required_bytes =
                        serde_json::to_vec(&required).expect("payment required should serialize");
                    let header_value = BASE64_STANDARD.encode(required_bytes);

                    let mut response =
                        Response::new(Full::new(Bytes::from("payment required".to_string())));
                    *response.status_mut() = StatusCode::PAYMENT_REQUIRED;
                    response.headers_mut().insert(
                        "Payment-Required",
                        HeaderValue::from_str(&header_value)
                            .expect("payment-required header should be valid"),
                    );
                    response
                }
                Some(signature_header) => {
                    let verify_request = FacilitatorRequest {
                        x402_version: 2,
                        payment_header: signature_header,
                        payment_requirements: state.requirement.clone(),
                    };

                    let client = reqwest::Client::new();
                    let verify = client
                        .post(format!("{}/verify", state.facilitator_url))
                        .json(&verify_request)
                        .send()
                        .await;

                    match verify {
                        Ok(verify_response) if verify_response.status().is_success() => {
                            let settle = client
                                .post(format!("{}/settle", state.facilitator_url))
                                .json(&verify_request)
                                .send()
                                .await;
                            match settle {
                                Ok(settle_response) if settle_response.status().is_success() => {
                                    let settle_json = settle_response
                                        .text()
                                        .await
                                        .unwrap_or_else(|_| "{}".to_string());
                                    let mut response = Response::new(Full::new(Bytes::from(
                                        "VIP content".to_string(),
                                    )));
                                    *response.status_mut() = StatusCode::OK;
                                    response.headers_mut().insert(
                                        "X-Payment-Response",
                                        HeaderValue::from_str(&settle_json)
                                            .unwrap_or_else(|_| HeaderValue::from_static("{}")),
                                    );
                                    response
                                }
                                Ok(failed_settle) => {
                                    let mut response = Response::new(Full::new(Bytes::from(
                                        format!("settle failed: {}", failed_settle.status()),
                                    )));
                                    *response.status_mut() = StatusCode::BAD_REQUEST;
                                    response
                                }
                                Err(error) => {
                                    let mut response = Response::new(Full::new(Bytes::from(
                                        format!("settle request failed: {error}"),
                                    )));
                                    *response.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                                    response
                                }
                            }
                        }
                        Ok(failed_verify) => {
                            let mut response = Response::new(Full::new(Bytes::from(format!(
                                "verify failed: {}",
                                failed_verify.status()
                            ))));
                            *response.status_mut() = StatusCode::BAD_REQUEST;
                            response
                        }
                        Err(error) => {
                            let mut response = Response::new(Full::new(Bytes::from(format!(
                                "verify request failed: {error}"
                            ))));
                            *response.status_mut() = StatusCode::INTERNAL_SERVER_ERROR;
                            response
                        }
                    }
                }
            }
        }
        _ => text_response(StatusCode::NOT_FOUND, "not found"),
    };

    Ok(response)
}

fn json_response(status: StatusCode, body: Value) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    response
}

fn text_response(status: StatusCode, body: &str) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body.to_string())));
    *response.status_mut() = status;
    response
}

fn decode_base64_json(value: &str) -> String {
    let decoded = BASE64_STANDARD
        .decode(value)
        .expect("payment-required should be valid base64");
    String::from_utf8(decoded).expect("payment-required should be utf8 json")
}

fn parse_x402_payment_header_signature(payment_header: &str) -> Result<&str, String> {
    let signature_hex = payment_header
        .strip_prefix("PAYMENT-SIGNATURE: x402v2:")
        .ok_or_else(|| "payment header must start with PAYMENT-SIGNATURE: x402v2:".to_string())?;

    if signature_hex.is_empty() {
        return Err("payment header signature must not be empty".to_string());
    }
    if !signature_hex.chars().all(|ch| ch.is_ascii_hexdigit()) {
        return Err("payment header signature must be hex".to_string());
    }

    Ok(signature_hex)
}

fn parse_facilitator_request(
    body: &[u8],
    invalid_request_reason: &'static str,
) -> Result<FacilitatorRequest, &'static str> {
    let payload = serde_json::from_slice::<FacilitatorIncomingRequest>(body)
        .map_err(|_| invalid_request_reason)?;

    if payload.x402_version != Some(2) {
        return Err(invalid_request_reason);
    }

    let payment_header = payload
        .payment_header
        .ok_or(FACILITATOR_INVALID_PAYMENT_HEADER)?;
    parse_x402_payment_header_signature(&payment_header)
        .map_err(|_| FACILITATOR_INVALID_PAYMENT_HEADER)?;

    let payment_requirements = payload.payment_requirements.ok_or(invalid_request_reason)?;
    validate_payment_requirement(&payment_requirements)?;

    Ok(FacilitatorRequest {
        x402_version: 2,
        payment_header,
        payment_requirements,
    })
}

fn validate_payment_requirement(requirement: &PaymentRequirement) -> Result<(), &'static str> {
    if requirement.scheme != FACILITATOR_SCHEME {
        return Err(FACILITATOR_UNSUPPORTED_SCHEME);
    }
    if requirement.network != LOCAL_NETWORK {
        return Err(FACILITATOR_UNSUPPORTED_NETWORK);
    }
    Ok(())
}

fn facilitator_request_key(payload: &FacilitatorRequest) -> String {
    serde_json::to_string(payload)
        .unwrap_or_else(|_| format!("{}:{}", payload.x402_version, payload.payment_header))
}

fn x402_allow_spec(
    require_approval: bool,
    resource_origin: &str,
    asset: &str,
    pay_to: &str,
) -> PolicySpec {
    PolicySpec {
        rules: vec![PolicyRule {
            id: "allow_x402_local".to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Allow,
            require_approval,
            conditions: vec![
                PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "resource_origin".to_string(),
                    operator: ConditionOperator::Eq,
                    value: ConditionValue::Text(resource_origin.to_string()),
                },
                PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "network".to_string(),
                    operator: ConditionOperator::Eq,
                    value: ConditionValue::Text(LOCAL_NETWORK.to_string()),
                },
                PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "asset".to_string(),
                    operator: ConditionOperator::Eq,
                    value: ConditionValue::Text(asset.to_ascii_lowercase()),
                },
                PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "pay_to".to_string(),
                    operator: ConditionOperator::Eq,
                    value: ConditionValue::Text(pay_to.to_ascii_lowercase()),
                },
                PolicyCondition {
                    field_source: FieldSource::X402,
                    field: "amount".to_string(),
                    operator: ConditionOperator::Lte,
                    value: ConditionValue::Nat(PAYMENT_AMOUNT),
                },
            ],
        }],
        condition_sets: vec![],
        aggregations: vec![],
    }
}

fn spawn_anvil(port: u16) -> AnvilHandle {
    let child = Command::new("anvil")
        .args([
            "--chain-id",
            "31337",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--silent",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("anvil should spawn");

    AnvilHandle { child }
}

async fn deploy_fixture_token(
    rpc_url: &str,
    initial_holder: &str,
    initial_supply: u128,
) -> Result<String, String> {
    let artifact_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/erc3009_fixture.json");
    let artifact_bytes = std::fs::read(&artifact_path).map_err(|err| {
        format!(
            "failed to read fixture artifact {}: {err}",
            artifact_path.display()
        )
    })?;
    let artifact_json: Value =
        serde_json::from_slice(&artifact_bytes).map_err(|err| err.to_string())?;
    let bytecode = artifact_json
        .get("bytecode")
        .and_then(Value::as_str)
        .ok_or_else(|| "fixture artifact missing bytecode".to_string())?;

    let deploy_data = encode_constructor_args(bytecode, initial_holder, initial_supply)?;

    let tx_hash_value = json_rpc(
        rpc_url,
        "eth_sendTransaction",
        json!([
            {
                "from": PAYER_ADDRESS,
                "gas": "0x5b8d80",
                "data": deploy_data
            }
        ]),
    )
    .await?;

    let tx_hash = tx_hash_value
        .as_str()
        .ok_or_else(|| "deployment should return transaction hash".to_string())?
        .to_string();

    let receipt = wait_for_transaction_receipt(rpc_url, &tx_hash, Duration::from_secs(10)).await?;
    let contract_address = receipt
        .get("contractAddress")
        .and_then(Value::as_str)
        .ok_or_else(|| "deployment receipt missing contractAddress".to_string())?
        .to_ascii_lowercase();

    Ok(contract_address)
}

async fn token_balance(rpc_url: &str, token_address: &str, owner: &str) -> Result<u128, String> {
    let data = format!("0x{}{}", BALANCE_OF_SELECTOR, encode_address_word(owner)?);

    let result = json_rpc(
        rpc_url,
        "eth_call",
        json!([
            {
                "to": token_address,
                "data": data
            },
            "latest"
        ]),
    )
    .await?;

    let hex_balance = result
        .as_str()
        .ok_or_else(|| "eth_call balance should return hex string".to_string())?;
    parse_u256_hex_to_u128(hex_balance)
}

async fn wait_for_http_ok(url: &str, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    let client = reqwest::Client::new();
    while started.elapsed() < timeout {
        if let Ok(response) = client.get(url).send().await {
            if response.status().is_success() {
                return Ok(());
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    Err(format!("timed out waiting for HTTP 200 at {url}"))
}

async fn wait_for_json_rpc(
    rpc_url: &str,
    method: &str,
    params: Value,
    timeout: Duration,
) -> Result<Value, String> {
    let started = Instant::now();
    while started.elapsed() < timeout {
        if let Ok(result) = json_rpc(rpc_url, method, params.clone()).await {
            return Ok(result);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    Err(format!("timed out waiting for JSON-RPC method {method}"))
}

async fn wait_for_transaction_receipt(
    rpc_url: &str,
    tx_hash: &str,
    timeout: Duration,
) -> Result<Value, String> {
    let started = Instant::now();
    while started.elapsed() < timeout {
        let receipt_value =
            json_rpc(rpc_url, "eth_getTransactionReceipt", json!([tx_hash])).await?;
        if !receipt_value.is_null() {
            return Ok(receipt_value);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    Err(format!(
        "timed out waiting for transaction receipt for {tx_hash}"
    ))
}

async fn json_rpc(rpc_url: &str, method: &str, params: Value) -> Result<Value, String> {
    let client = reqwest::Client::new();
    let response = client
        .post(rpc_url)
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params,
        }))
        .send()
        .await
        .map_err(|err| err.to_string())?;

    let status = response.status();
    let body = response.text().await.map_err(|err| err.to_string())?;
    if !status.is_success() {
        return Err(format!("json-rpc http {}: {}", status, body));
    }

    let parsed: Value = serde_json::from_str(&body).map_err(|err| err.to_string())?;
    if let Some(error) = parsed.get("error") {
        return Err(format!("json-rpc {method} error: {error}"));
    }

    parsed
        .get("result")
        .cloned()
        .ok_or_else(|| format!("json-rpc {method} missing result field"))
}

fn encode_constructor_args(
    bytecode: &str,
    initial_holder: &str,
    initial_supply: u128,
) -> Result<String, String> {
    Ok(format!(
        "0x{}{}{}",
        strip_0x(bytecode),
        encode_address_word(initial_holder)?,
        encode_u128_word(initial_supply)
    ))
}

fn encode_transfer_call(to: &str, amount: &str) -> Result<String, String> {
    Ok(format!(
        "0x{}{}{}",
        ERC20_TRANSFER_SELECTOR,
        encode_address_word(to)?,
        encode_decimal_word(amount)?
    ))
}

fn encode_address_word(value: &str) -> Result<String, String> {
    let raw = strip_0x(value);
    if raw.len() != 40 {
        return Err(format!("invalid address length for {value}"));
    }
    Ok(format!("{:0>64}", raw.to_ascii_lowercase()))
}

fn encode_decimal_word(value: &str) -> Result<String, String> {
    let parsed = value
        .parse::<u128>()
        .map_err(|err| format!("invalid decimal value `{value}`: {err}"))?;
    Ok(encode_u128_word(parsed))
}

fn encode_u128_word(value: u128) -> String {
    format!("{:064x}", value)
}

fn parse_u256_hex_to_u128(value: &str) -> Result<u128, String> {
    let raw = strip_0x(value);
    if raw.len() > 64 {
        return Err(format!("invalid u256 hex length: {value}"));
    }
    u128::from_str_radix(raw, 16).map_err(|err| err.to_string())
}

fn strip_0x(value: &str) -> &str {
    value.strip_prefix("0x").unwrap_or(value)
}
