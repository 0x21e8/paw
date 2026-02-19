import { AgentWalletCanisterClient } from "./canister-client.js";
import {
  defaultBootstrapConfigPath,
  readBootstrapConfig,
  resolveBootstrapConfig,
  writeBootstrapConfig,
} from "./bootstrap-config.js";
import { EvmActions } from "./evm-actions.js";
import { AgentWalletError } from "./errors.js";
import { loadOrCreateIdentity } from "./identity.js";
import { X402PaymentEngine } from "./x402-engine.js";
import type {
  AgentWalletActor,
  AgentWalletConfig,
  BuildSignedEvmTransactionInput,
  BuildSignedEvmTransactionResult,
  BuildX402PaymentHeaderResult,
  ExecuteRequestOptions,
  ExecuteRequestResult,
  PaymentOptions,
  RawTransactionProvider,
  RequestStatus,
  SubmitRequestResult,
  SubmitTxFinalityInput,
  TransferInput,
  ApproveInput,
  ContractCallInput,
  WalletInfo,
} from "./types.js";

export interface WalletBalanceTokenResult {
  token: string;
  ok: boolean;
  balance?: string;
  reasonCode?: string;
  message?: string;
}

export interface WalletBalanceInput {
  chainId: number;
  walletId?: string;
  blockTag?: string;
  strict?: boolean;
  rpcUrl: string;
  rpcHeaders?: Record<string, string>;
  tokens: string[];
}

export interface WalletBalanceResult {
  walletId: string;
  evmAddress: string;
  chainId: number;
  blockTag: string;
  nativeBalance: string;
  tokenBalances: WalletBalanceTokenResult[];
}

function normalizeRpcHeaders(rpcHeaders?: Record<string, string>): Headers {
  const headers = new Headers(rpcHeaders ?? {});
  headers.set("Content-Type", "application/json");
  return headers;
}

function encodeErc20BalanceOfCall(address: string): string {
  const selector = "70a08231";
  const paddedAddress = address.toLowerCase().slice(2).padStart(64, "0");
  return `0x${selector}${paddedAddress}`;
}

async function requestJsonRpcResult(
  rpcUrl: string,
  input: { method: string; params: unknown[]; headers?: Headers },
): Promise<string> {
  const response = await fetch(rpcUrl, {
    method: "POST",
    headers: input.headers ?? new Headers({ "Content-Type": "application/json" }),
    body: JSON.stringify({
      jsonrpc: "2.0",
      id: 1,
      method: input.method,
      params: input.params,
    }),
  });

  if (!response.ok) {
    const responseText = await response.text();
    throw new AgentWalletError(`RPC HTTP ${response.status}: ${responseText}`);
  }

  const payload = await response.json();
  if (payload.error) {
    const code = payload.error.code ?? "unknown";
    const message = payload.error.message ?? "unknown";
    throw new AgentWalletError(`RPC error (${code}): ${message}`);
  }

  return payload.result;
}

async function defaultActorFactory(input: {
  canisterId: string;
  host: string;
  identity: unknown;
}): Promise<AgentWalletActor> {
  // @ts-ignore - optional peer dependency resolved in consumer projects.
  const { Actor, HttpAgent } = await import("@icp-sdk/core/agent");
  // @ts-ignore - JS declaration file generated from canister did.
  const { idlFactory } = await import("./generated/declarations/agent-wallet.did.js");

  const agent = HttpAgent.createSync({
    host: input.host,
    identity: input.identity as any,
  });

  if (input.host.includes("localhost") || input.host.includes("127.0.0.1")) {
    await agent.fetchRootKey();
  }

  return Actor.createActor(idlFactory, {
    agent,
    canisterId: input.canisterId,
  }) as AgentWalletActor;
}

export class AgentWallet {
  private readonly canisterClient: AgentWalletCanisterClient;
  private readonly paymentEngine: X402PaymentEngine;
  private readonly evmActions: EvmActions;
  private walletInfo: WalletInfo;

  private constructor(input: {
    canisterClient: AgentWalletCanisterClient;
    paymentEngine: X402PaymentEngine;
    evmActions: EvmActions;
    walletInfo: WalletInfo;
  }) {
    this.canisterClient = input.canisterClient;
    this.paymentEngine = input.paymentEngine;
    this.evmActions = input.evmActions;
    this.walletInfo = input.walletInfo;
  }

  static async create(config: AgentWalletConfig): Promise<AgentWallet> {
    const resolvedIdentityPath = config.identityPath ?? "./agent-identity.json";
    const persistedBootstrapConfig = await readBootstrapConfig(
      config.configPath ?? defaultBootstrapConfigPath(resolvedIdentityPath),
    );
    const resolvedBootstrap = resolveBootstrapConfig(
      {
        canisterId: config.canisterId,
        host: config.host,
        inviteUrl: config.inviteUrl,
        inviteId: config.inviteId,
        inviteSecret: config.inviteSecret,
        identityPath: resolvedIdentityPath,
        configPath: config.configPath,
      },
      persistedBootstrapConfig,
    );

    const { identity } = await loadOrCreateIdentity({
      identityPath: resolvedIdentityPath,
      identity: config.identity,
    });

    const actor = config.actor
      ? config.actor
      : await (config.createActor ?? defaultActorFactory)({
          canisterId: resolvedBootstrap.canisterId,
          host: resolvedBootstrap.host,
          identity,
        });

    const canisterClient = new AgentWalletCanisterClient({ actor });

    let walletInfo: WalletInfo;
    try {
      walletInfo = await canisterClient.getWalletInfo();
    } catch (error) {
      if (!resolvedBootstrap.inviteId || !resolvedBootstrap.inviteSecret) {
        throw error;
      }

      await canisterClient.claimInvite({
        inviteId: resolvedBootstrap.inviteId,
        inviteSecret: resolvedBootstrap.inviteSecret,
      });

      walletInfo = await canisterClient.getWalletInfo();
    }

    if (!walletInfo.principal) {
      walletInfo.principal =
        typeof (identity.getPrincipal() as { toText?: () => string })?.toText === "function"
          ? (identity.getPrincipal() as { toText: () => string }).toText()
          : String(identity.getPrincipal());
    }

    await writeBootstrapConfig(resolvedBootstrap.bootstrapConfigPath, {
      version: 1,
      canisterId: resolvedBootstrap.canisterId,
      host: resolvedBootstrap.host,
      updatedAtNs: BigInt(Date.now()) * 1_000_000n,
    });

    const paymentEngine = new X402PaymentEngine({
      canisterClient,
      defaultFacilitatorUrl:
        config.defaultFacilitatorUrl ?? "https://x402-facilitator.coinbase.com",
      allowedFacilitatorUrls: config.allowedFacilitatorUrls,
      requireChallengeFacilitator: config.requireChallengeFacilitator ?? false,
      approvalPollIntervalMs: config.approvalPollIntervalMs,
      defaultApprovalTimeoutMs: config.defaultApprovalTimeoutMs,
      supportedCapabilities: config.facilitatorCapabilities,
    });

    const evmActions = new EvmActions({
      canisterClient,
      defaultWalletId: () => walletInfo.walletId,
    });

    return new AgentWallet({
      canisterClient,
      paymentEngine,
      evmActions,
      walletInfo,
    });
  }

  async fetchWithPayment(
    url: string | URL,
    init?: RequestInit,
    opts?: PaymentOptions,
  ): Promise<Response> {
    return this.paymentEngine.fetchWithPayment(this.walletInfo.walletId, url, init, opts);
  }

  async send(input: TransferInput): Promise<SubmitRequestResult> {
    return this.evmActions.transfer(input);
  }

  async transfer(input: TransferInput): Promise<SubmitRequestResult> {
    return this.evmActions.transfer(input);
  }

  async approve(input: ApproveInput): Promise<SubmitRequestResult> {
    return this.evmActions.approve(input);
  }

  async contractCall(input: ContractCallInput): Promise<SubmitRequestResult> {
    return this.evmActions.contractCall(input);
  }

  async waitForApproval(
    requestId: string,
    opts?: { timeoutMs?: number; intervalMs?: number },
  ): Promise<RequestStatus> {
    const status = await this.canisterClient.pollForApproval(requestId, opts);
    if (status === "PendingApproval") {
      throw new AgentWalletError(`Request is still pending approval: ${requestId}`);
    }

    return status;
  }

  async buildSignedEvmTransaction(
    input: BuildSignedEvmTransactionInput,
  ): Promise<BuildSignedEvmTransactionResult> {
    return this.canisterClient.buildSignedEvmTransaction(input);
  }

  async executeRequest(
    requestId: string,
    provider: RawTransactionProvider,
    envelopeOptions: Omit<BuildSignedEvmTransactionInput, "requestId">,
    options: ExecuteRequestOptions = {},
  ): Promise<ExecuteRequestResult> {
    if (options.waitForApproval) {
      const waitOptions =
        typeof options.waitForApproval === "object" ? options.waitForApproval : undefined;
      const status = await this.waitForApproval(requestId, waitOptions);
      if (status !== "Approved" && status !== "Processing") {
        throw new AgentWalletError(
          `Request is not executable after approval wait: ${requestId} is ${status}`,
        );
      }
    }

    const signed = await this.buildSignedEvmTransaction({
      requestId,
      ...envelopeOptions,
    });

    const broadcastResult = await provider.request({
      method: "eth_sendRawTransaction",
      params: [signed.signedTx.rawTxHex],
    });
    if (typeof broadcastResult !== "string") {
      throw new AgentWalletError(
        `RPC provider returned invalid eth_sendRawTransaction result type: ${typeof broadcastResult}`,
      );
    }
    const broadcastTxHash = broadcastResult;
    if (broadcastTxHash.toLowerCase() !== signed.signedTx.txHash.toLowerCase()) {
      throw new AgentWalletError(
        `Broadcast tx hash mismatch: expected ${signed.signedTx.txHash}, got ${broadcastTxHash}`,
      );
    }

    const callbackStatus = await this.submitTxHash(requestId, broadcastTxHash);

    return {
      requestId,
      signedTx: signed.signedTx,
      broadcastTxHash,
      callbackStatus,
    };
  }

  async submitTxHash(requestId: string, txHash: string): Promise<RequestStatus> {
    return this.canisterClient.submitTxHashCallback(requestId, txHash);
  }

  async submitTxFinality(
    requestId: string,
    finality: Omit<SubmitTxFinalityInput, "requestId">,
  ): Promise<RequestStatus> {
    return this.canisterClient.submitTxFinalityCallback({
      requestId,
      ...finality,
    });
  }

  async getWalletInfo(): Promise<WalletInfo> {
    return this.walletInfo;
  }

  async refreshWalletInfo(): Promise<WalletInfo> {
    this.walletInfo = await this.canisterClient.getWalletInfo();
    return this.walletInfo;
  }

  async getWalletBalance(input: WalletBalanceInput): Promise<WalletBalanceResult> {
    const info = await this.getWalletInfo();
    if (input.walletId && input.walletId !== info.walletId) {
      throw new Error("wallet balance resolved wallet id does not match --wallet-id");
    }

    const headers = normalizeRpcHeaders(input.rpcHeaders);
    const blockTag = input.blockTag ?? "latest";
    const nativeBalance = await requestJsonRpcResult(input.rpcUrl, {
      method: "eth_getBalance",
      params: [info.evmAddress, blockTag],
      headers,
    });

    if (typeof nativeBalance !== "string") {
      throw new Error(`RPC returned non-string native balance: ${typeof nativeBalance}`);
    }

    const tokenBalances: WalletBalanceTokenResult[] = [];
    for (const token of input.tokens) {
      try {
        const tokenBalance = await requestJsonRpcResult(input.rpcUrl, {
          method: "eth_call",
          params: [
            {
              to: token,
              data: encodeErc20BalanceOfCall(info.evmAddress),
            },
            blockTag,
          ],
          headers,
        });
        if (typeof tokenBalance !== "string") {
          throw new Error(`RPC returned non-string token balance: ${typeof tokenBalance}`);
        }

        tokenBalances.push({ token, ok: true, balance: tokenBalance });
      } catch (error) {
        tokenBalances.push({
          token,
          ok: false,
          reasonCode: "token_balance_read_failed",
          message: error instanceof Error ? error.message : String(error),
        });
      }
    }

    const tokenFailures = tokenBalances.filter((entry) => entry.ok === false);
    if (input.strict && tokenFailures.length > 0) {
      const error = new Error(`Token balance read failed for ${tokenFailures.length} token(s)`);
      (error as Error & { reasonCode?: string }).reasonCode = "token_balance_read_failed";
      (error as Error & { tokenFailures?: unknown[] }).tokenFailures = tokenFailures;
      throw error;
    }

    return {
      walletId: info.walletId,
      evmAddress: info.evmAddress,
      chainId: input.chainId,
      blockTag,
      nativeBalance,
      tokenBalances,
    };
  }

  _debugCanisterClient(): AgentWalletCanisterClient {
    return this.canisterClient;
  }
}

export * from "./errors.js";
export * from "./types.js";
export * from "./policy-authoring.js";
export { parseInviteUrl } from "./invite-url.js";
export { AgentWalletCanisterClient } from "./canister-client.js";
export { createMcpToolServer } from "./adapters/mcp.js";
