#![allow(dead_code)]

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use backend::api::dto::{
    ApiResult, ClaimAgentInviteInput, CreateAgentInput, CreateAgentInviteInput, CreatePolicyInput,
    CreatePolicyResponse, CreateWalletInput, CreateWalletResponse, InitArgs, RegisterUserInput,
    RegisterUserResponse, SetWalletPolicyBindingInput,
};
use backend::config::RuntimeConfigInput;
use backend::domain::agent::{AgentRecord, AgentWallet};
use backend::domain::policy::{
    ChainType, ConditionOperator, ConditionValue, FieldSource, PolicyAction, PolicyCondition,
    PolicyRule, PolicySpec, WalletPolicyBinding,
};
use backend::domain::request::{EvmIntent, RequestIntent};
use candid::{decode_one, encode_one, Principal};
use pocket_ic::{PocketIc, PocketIcBuilder, LATEST_SERVER_VERSION};
use reqwest::Url;

fn shared_pocket_ic_server_url() -> &'static Url {
    static SERVER_URL: OnceLock<Url> = OnceLock::new();

    SERVER_URL.get_or_init(|| {
        if let Some(explicit_url) = std::env::var("AGENT_WALLET_POCKET_IC_SERVER_URL")
            .ok()
            .or_else(|| std::env::var("POCKET_IC_SERVER_URL").ok())
        {
            return Url::parse(&explicit_url).unwrap_or_else(|error| {
                panic!(
                    "invalid PocketIC server URL '{}': {}",
                    explicit_url, error
                )
            });
        }

        let timeout_secs = std::env::var("AGENT_WALLET_POCKET_IC_START_TIMEOUT_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(20);
        let timeout = Duration::from_secs(timeout_secs);
        let startup_retries = std::env::var("AGENT_WALLET_POCKET_IC_START_RETRIES")
            .ok()
            .and_then(|value| value.parse::<u32>().ok())
            .unwrap_or(4);
        let ttl_secs = std::env::var("AGENT_WALLET_POCKET_IC_TTL_SECS")
            .ok()
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or(120);

        let binary_path = std::env::var_os("POCKET_IC_BIN").map(PathBuf::from).unwrap_or_else(|| {
            std::env::temp_dir()
                .join(format!("pocket-ic-server-{LATEST_SERVER_VERSION}"))
                .join("pocket-ic")
        });

        if !binary_path.exists() {
            panic!(
                "PocketIC binary not found at {}. Set AGENT_WALLET_POCKET_IC_SERVER_URL/POCKET_IC_SERVER_URL, set POCKET_IC_BIN, or run a PocketIC-backed test once to download it.",
                binary_path.display()
            );
        }

        let mut last_error = String::new();
        for attempt in 1..=startup_retries {
            let port_file = std::env::temp_dir().join(format!(
                "pocket_ic_agent_wallet_{}_{}.port",
                std::process::id(),
                attempt
            ));
            let _ = std::fs::remove_file(&port_file);

            let mut cmd = Command::new(&binary_path);
            cmd.arg("--port-file").arg(&port_file);
            cmd.arg("--ttl").arg(ttl_secs.to_string());
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }

            let mut child = match cmd.spawn() {
                Ok(child) => child,
                Err(error) => {
                    last_error = format!(
                        "attempt {attempt}/{startup_retries}: failed to spawn {}: {error}",
                        binary_path.display()
                    );
                    continue;
                }
            };

            let deadline = Instant::now() + timeout;
            let mut started_url: Option<Url> = None;

            while Instant::now() < deadline {
                if let Ok(port_string) = std::fs::read_to_string(&port_file) {
                    if let Ok(port) = port_string.trim().parse::<u16>() {
                        started_url = Some(
                            Url::parse(&format!("http://127.0.0.1:{port}/"))
                                .expect("pocketic server url should parse"),
                        );
                        break;
                    }
                }

                match child.try_wait() {
                    Ok(Some(status)) => {
                        last_error = format!(
                            "attempt {attempt}/{startup_retries}: pocket-ic server exited early with status {status}"
                        );
                        break;
                    }
                    Ok(None) => {}
                    Err(error) => {
                        last_error = format!(
                            "attempt {attempt}/{startup_retries}: failed to poll pocket-ic server process: {error}"
                        );
                        break;
                    }
                }

                std::thread::sleep(Duration::from_millis(25));
            }

            if let Some(url) = started_url {
                return url;
            }

            if last_error.is_empty() {
                last_error = format!(
                    "attempt {attempt}/{startup_retries}: timeout waiting {}s for pocket-ic server port file {}",
                    timeout_secs,
                    port_file.display()
                );
            }

            let _ = child.kill();
            let _ = child.wait();
            std::thread::sleep(Duration::from_millis(150 * attempt as u64));
        }

        panic!(
            "failed to start shared PocketIC server after {startup_retries} attempts: {last_error}"
        );
    })
}

pub fn principal(seed: u8) -> Principal {
    Principal::self_authenticating([seed; 32])
}

pub fn wasm_module() -> &'static Vec<u8> {
    static WASM: OnceLock<Vec<u8>> = OnceLock::new();

    WASM.get_or_init(|| {
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cargo_bin = std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string());

        let status = Command::new(cargo_bin)
            .current_dir(&manifest_dir)
            .args([
                "build",
                "--target",
                "wasm32-unknown-unknown",
                "--release",
                "-p",
                "backend",
            ])
            .status()
            .expect("cargo build should run for wasm module");
        assert!(
            status.success(),
            "wasm build must succeed for integration tests"
        );

        let target_dir = std::env::var("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|_| manifest_dir.join("target"));
        let wasm_path = target_dir.join("wasm32-unknown-unknown/release/backend.wasm");

        std::fs::read(&wasm_path)
            .unwrap_or_else(|_| panic!("failed to read wasm module at {}", wasm_path.display()))
    })
}

pub fn setup_canister(_approvers: Vec<Principal>, controller: Principal) -> (PocketIc, Principal) {
    setup_canister_with_config(
        _approvers,
        controller,
        Some(RuntimeConfigInput {
            require_signup_invite_code: Some(false),
            ..RuntimeConfigInput::default()
        }),
    )
}

pub fn setup_canister_with_config(
    _approvers: Vec<Principal>,
    controller: Principal,
    config: Option<RuntimeConfigInput>,
) -> (PocketIc, Principal) {
    let pic = PocketIcBuilder::new()
        .with_server_url(shared_pocket_ic_server_url().clone())
        .with_application_subnet()
        .with_ii_subnet()
        .build();
    let canister_id = pic.create_canister();
    pic.add_cycles(canister_id, 2_000_000_000_000);
    pic.set_controllers(canister_id, None, vec![controller])
        .expect("setting controller should succeed");
    pic.install_canister(
        canister_id,
        wasm_module().clone(),
        encode_one(InitArgs { config }).expect("init args should encode"),
        Some(controller),
    );

    (pic, canister_id)
}

pub fn update_call<T>(
    pic: &PocketIc,
    canister_id: Principal,
    caller: Principal,
    method: &str,
    arg: Vec<u8>,
) -> T
where
    T: candid::CandidType + for<'de> candid::Deserialize<'de>,
{
    let bytes = pic
        .update_call(canister_id, caller, method, arg)
        .unwrap_or_else(|err| panic!("{method} failed: {err:?}"));

    decode_one(&bytes).unwrap_or_else(|_| panic!("{method} response decode failed"))
}

pub fn query_call<T>(
    pic: &PocketIc,
    canister_id: Principal,
    caller: Principal,
    method: &str,
    arg: Vec<u8>,
) -> T
where
    T: candid::CandidType + for<'de> candid::Deserialize<'de>,
{
    let bytes = pic
        .query_call(canister_id, caller, method, arg)
        .unwrap_or_else(|err| panic!("{method} failed: {err:?}"));

    decode_one(&bytes).unwrap_or_else(|_| panic!("{method} response decode failed"))
}

pub fn transfer_intent(amount: u128, to: &str) -> RequestIntent {
    RequestIntent {
        method: "eth_sendTransaction".to_string(),
        chain_id: 8453,
        evm: EvmIntent::Transfer {
            token: None,
            to: to.to_string(),
            amount: amount.to_string(),
        },
    }
}

pub fn allow_transfer_spec(max_amount: u128, require_approval: bool) -> PolicySpec {
    PolicySpec {
        rules: vec![PolicyRule {
            id: "allow_transfer".to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Allow,
            require_approval,
            conditions: vec![PolicyCondition {
                field_source: FieldSource::Tx,
                field: "amount".to_string(),
                operator: ConditionOperator::Lte,
                value: ConditionValue::Nat(max_amount),
            }],
        }],
        condition_sets: vec![],
        aggregations: vec![],
    }
}

pub fn deny_transfer_to_spec(deny_to: &str) -> PolicySpec {
    PolicySpec {
        rules: vec![PolicyRule {
            id: "deny_to".to_string(),
            method: "eth_sendTransaction".to_string(),
            action: PolicyAction::Deny,
            require_approval: false,
            conditions: vec![PolicyCondition {
                field_source: FieldSource::Tx,
                field: "to".to_string(),
                operator: ConditionOperator::Eq,
                value: ConditionValue::Text(deny_to.to_string()),
            }],
        }],
        condition_sets: vec![],
        aggregations: vec![],
    }
}

pub fn create_policy(
    pic: &PocketIc,
    canister_id: Principal,
    _controller: Principal,
    owner_id: Principal,
    spec: PolicySpec,
) -> String {
    let registration: ApiResult<RegisterUserResponse> = update_call(
        pic,
        canister_id,
        owner_id,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some(format!("user-{}", owner_id.to_text())),
            invite_code: None,
        })
        .expect("register user input should encode"),
    );
    if let Err(err) = registration {
        assert_eq!(
            err.reason_code, "user_already_registered",
            "owner registration failed before policy creation: {err:?}"
        );
    }

    let response: ApiResult<CreatePolicyResponse> = update_call(
        pic,
        canister_id,
        owner_id,
        "create_policy",
        encode_one(CreatePolicyInput {
            owner_id,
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

pub fn register_agent(
    pic: &PocketIc,
    canister_id: Principal,
    controller: Principal,
    agent: Principal,
) -> AgentRecord {
    let create: ApiResult<backend::api::dto::CreateAgentResponse> = update_call(
        pic,
        canister_id,
        controller,
        "create_agent",
        encode_one(CreateAgentInput {
            principal: agent,
            label: "registered".to_string(),
            metadata: None,
            policy_binding: None,
        })
        .expect("create input should encode"),
    );
    create.expect("agent registration should succeed").agent
}

pub fn bind_wallet_policy(
    pic: &PocketIc,
    canister_id: Principal,
    wallet_owner: Principal,
    wallet_id: &str,
    policy_ids: Vec<String>,
) -> WalletPolicyBinding {
    let binding: ApiResult<WalletPolicyBinding> = update_call(
        pic,
        canister_id,
        wallet_owner,
        "set_wallet_policy_binding",
        encode_one(SetWalletPolicyBindingInput {
            wallet_id: wallet_id.to_string(),
            policy_ids,
        })
        .expect("binding input should encode"),
    );

    binding.expect("binding update should succeed")
}

pub fn register_user(
    pic: &PocketIc,
    canister_id: Principal,
    caller: Principal,
) -> RegisterUserResponse {
    let response: ApiResult<RegisterUserResponse> = update_call(
        pic,
        canister_id,
        caller,
        "register_user",
        encode_one(RegisterUserInput {
            display_name: Some(format!("user-{}", caller.to_text())),
            invite_code: None,
        })
        .expect("register user input should encode"),
    );

    response.expect("user registration should succeed")
}

pub fn create_wallet(
    pic: &PocketIc,
    canister_id: Principal,
    owner: Principal,
    agent_principal: Principal,
    label: &str,
) -> AgentWallet {
    let response: ApiResult<CreateWalletResponse> = update_call(
        pic,
        canister_id,
        owner,
        "create_wallet",
        encode_one(CreateWalletInput {
            label: label.to_string(),
            metadata: None,
        })
        .expect("create wallet input should encode"),
    );

    let wallet = response.expect("wallet creation should succeed").wallet;
    let _ = link_wallet_agent_via_invite(
        pic,
        canister_id,
        owner,
        agent_principal,
        &wallet.wallet_id,
        1_000_000_000_000,
    );
    wallet
}

pub fn register_user_and_create_wallet(
    pic: &PocketIc,
    canister_id: Principal,
    owner: Principal,
    agent_principal: Principal,
    _label: &str,
) -> AgentWallet {
    let registered = register_user(pic, canister_id, owner);
    let default_wallet = registered.default_wallet;
    let _ = link_wallet_agent_via_invite(
        pic,
        canister_id,
        owner,
        agent_principal,
        &default_wallet.wallet_id,
        1_000_000_000_000,
    );
    default_wallet
}

pub fn link_wallet_agent_via_invite(
    pic: &PocketIc,
    canister_id: Principal,
    owner: Principal,
    agent: Principal,
    wallet_id: &str,
    _expires_at_ns: u64,
) -> backend::api::dto::ClaimAgentInviteResponse {
    let invite: ApiResult<backend::api::dto::CreateAgentInviteResponse> = update_call(
        pic,
        canister_id,
        owner,
        "create_agent_invite",
        encode_one(CreateAgentInviteInput {
            wallet_id: Some(wallet_id.to_string()),
            expected_principal: Some(agent),
            label: None,
            metadata: None,
            policy_binding: None,
            expires_at_ns: u64::MAX - 1,
        })
        .expect("create invite input should encode"),
    );
    let invite = invite.expect("wallet invite creation should succeed");

    let claimed: ApiResult<backend::api::dto::ClaimAgentInviteResponse> = update_call(
        pic,
        canister_id,
        agent,
        "claim_agent_invite",
        encode_one(ClaimAgentInviteInput {
            invite_id: invite.invite_id,
            invite_secret: invite.invite_secret,
            label_override: None,
        })
        .expect("claim invite input should encode"),
    );

    claimed.expect("wallet invite claim should succeed")
}
