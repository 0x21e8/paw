import type {
  ApproveInput,
  ContractCallInput,
  SubmitRequestResult,
  TransferInput,
} from "./types.js";

export interface EvmActionsClient {
  submitRequest(input: {
    walletId: string;
    explanation: string;
    dedupKey?: string;
    intent: {
      method: string;
      chainId: number;
      evm:
        | { kind: "Transfer"; to: string; amount: string; token?: string }
        | { kind: "Approve"; token: string; spender: string; amount: string }
        | { kind: "ContractCall"; to: string; calldata: string; value?: string };
    };
  }): Promise<SubmitRequestResult>;
}

export class EvmActions {
  private readonly canisterClient: EvmActionsClient;
  private readonly defaultWalletId: () => string;

  constructor(input: { canisterClient: EvmActionsClient; defaultWalletId: () => string }) {
    this.canisterClient = input.canisterClient;
    this.defaultWalletId = input.defaultWalletId;
  }

  async transfer(input: TransferInput): Promise<SubmitRequestResult> {
    return this.canisterClient.submitRequest({
      walletId: input.walletId ?? this.defaultWalletId(),
      explanation: input.explanation,
      dedupKey: input.dedupKey,
      intent: {
        method: "eth_sendTransaction",
        chainId: input.chainId,
        evm: {
          kind: "Transfer",
          to: input.to,
          amount: input.amount,
          token: input.token,
        },
      },
    });
  }

  async approve(input: ApproveInput): Promise<SubmitRequestResult> {
    return this.canisterClient.submitRequest({
      walletId: input.walletId ?? this.defaultWalletId(),
      explanation: input.explanation,
      dedupKey: input.dedupKey,
      intent: {
        method: "eth_sendTransaction",
        chainId: input.chainId,
        evm: {
          kind: "Approve",
          token: input.token,
          spender: input.spender,
          amount: input.amount,
        },
      },
    });
  }

  async contractCall(input: ContractCallInput): Promise<SubmitRequestResult> {
    return this.canisterClient.submitRequest({
      walletId: input.walletId ?? this.defaultWalletId(),
      explanation: input.explanation,
      dedupKey: input.dedupKey,
      intent: {
        method: "eth_sendTransaction",
        chainId: input.chainId,
        evm: {
          kind: "ContractCall",
          to: input.to,
          calldata: input.calldata,
          value: input.value,
        },
      },
    });
  }
}
