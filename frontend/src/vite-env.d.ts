/// <reference types="vite/client" />

declare module "*.css" {
  const content: string;
  export default content;
}

// Generated Candid bindings (excluded from tsc, checked by Vite)
declare module "*/declarations/agent_wallet.did" {
  export const idlFactory: import("@icp-sdk/core/agent").InterfaceFactory;
  export const canisterId: string;
  export type _SERVICE = Record<string, (...args: any[]) => Promise<any>>;
}

