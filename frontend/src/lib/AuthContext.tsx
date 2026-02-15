import React, {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import type { Identity } from "@icp-sdk/core/agent";
import { useAuth } from "../hooks/useAuth";
import { useActor } from "../hooks/useActor";

type WalletRecord = {
  wallet_id: string;
  owner_principal: any;
  agent_principal: any;
  label: string;
  metadata: [] | [string];
  status: any;
  evm_address: string;
  created_at_ns: bigint;
  updated_at_ns: bigint;
};

interface WalletContextType {
  identity: Identity | null;
  principal: string | null;
  isAuthenticated: boolean;
  isInitializing: boolean;
  isSignupInviteRequired: boolean;
  inviteCode: string;
  authError: string | null;
  wallets: WalletRecord[];
  selectedWalletId: string | null;
  selectedWallet: WalletRecord | null;
  setInviteCode: (value: string) => void;
  setSelectedWalletId: (walletId: string | null) => void;
  login: () => Promise<void>;
  logout: () => Promise<void>;
  refreshWallets: () => Promise<WalletRecord[]>;
  call: <T = any>(method: string, ...args: any[]) => Promise<T>;
}

const WalletContext = createContext<WalletContextType | null>(null);

function walletStorageKey(principal: string): string {
  return `agent-wallet:selected-wallet:${principal}`;
}

function errorMessage(error: unknown): string {
  if (!error) return "Unknown error";
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  try {
    return JSON.stringify(error);
  } catch {
    return String(error);
  }
}

function unwrapApiResult<T>(value: any): T {
  if (value && typeof value === "object") {
    if ("Ok" in value) {
      return value.Ok as T;
    }
    if ("Err" in value) {
      const err = value.Err as { reason_code?: string; message?: string };
      throw new Error(
        [err.reason_code, err.message].filter(Boolean).join(": ") ||
          "Canister call failed"
      );
    }
  }
  return value as T;
}

export function WalletProvider({ children }: { children: React.ReactNode }) {
  const auth = useAuth();
  const actorRef = useActor(auth.identity);
  const publicActorRef = useActor(null, { allowAnonymous: true });

  const [isSignupInviteRequired, setIsSignupInviteRequired] = useState(false);
  const [isSignupPolicyLoaded, setIsSignupPolicyLoaded] = useState(false);
  const [inviteCode, setInviteCodeState] = useState("");
  const [authError, setAuthError] = useState<string | null>(null);
  const [isBootstrapping, setIsBootstrapping] = useState(false);
  const [wallets, setWallets] = useState<WalletRecord[]>([]);
  const [selectedWalletIdState, setSelectedWalletIdState] = useState<string | null>(null);
  const pendingInviteCodeRef = useRef("");

  const call = useCallback(
    async <T = any,>(method: string, ...args: any[]): Promise<T> => {
      if (!actorRef) throw new Error("Not authenticated");
      const fn = (actorRef.actor as any)[method];
      if (!fn) throw new Error(`Method "${method}" not found on actor`);
      const value = await fn(...args);
      return unwrapApiResult<T>(value);
    },
    [actorRef]
  );

  const publicCall = useCallback(
    async <T = any,>(method: string, ...args: any[]): Promise<T> => {
      if (!publicActorRef) throw new Error("Public actor not available");
      const fn = (publicActorRef.actor as any)[method];
      if (!fn) throw new Error(`Method "${method}" not found on actor`);
      const value = await fn(...args);
      return unwrapApiResult<T>(value);
    },
    [publicActorRef]
  );

  const setSelectedWalletId = useCallback(
    (walletId: string | null) => {
      setSelectedWalletIdState(walletId);
      if (!auth.principal) return;
      const storageKey = walletStorageKey(auth.principal);
      if (walletId) {
        localStorage.setItem(storageKey, walletId);
      } else {
        localStorage.removeItem(storageKey);
      }
    },
    [auth.principal]
  );

  const refreshWallets = useCallback(async (): Promise<WalletRecord[]> => {
    const principal = auth.principal;
    if (!actorRef || !principal) {
      setWallets([]);
      setSelectedWalletIdState(null);
      return [];
    }

    const response = await (actorRef.actor as any).list_my_wallets([]);
    const nextWallets = (response.items ?? []) as WalletRecord[];
    setWallets(nextWallets);
    setSelectedWalletIdState((current) => {
      const availableIds = new Set(nextWallets.map((wallet) => wallet.wallet_id));
      if (current && availableIds.has(current)) {
        return current;
      }

      const storageKey = walletStorageKey(principal);
      const persisted = localStorage.getItem(storageKey);
      if (persisted && availableIds.has(persisted)) {
        return persisted;
      }

      const fallback = nextWallets[0]?.wallet_id ?? null;
      if (fallback) {
        localStorage.setItem(storageKey, fallback);
      } else {
        localStorage.removeItem(storageKey);
      }
      return fallback;
    });

    return nextWallets;
  }, [actorRef, auth.principal]);

  useEffect(() => {
    let cancelled = false;

    const loadSignupPolicy = async () => {
      if (!publicActorRef) return;
      try {
        const response = await publicCall<{ require_signup_invite_code: boolean }>(
          "get_signup_policy"
        );
        if (!cancelled) {
          setIsSignupInviteRequired(Boolean(response.require_signup_invite_code));
        }
      } catch {
        if (!cancelled) {
          setIsSignupInviteRequired(false);
        }
      } finally {
        if (!cancelled) {
          setIsSignupPolicyLoaded(true);
        }
      }
    };

    loadSignupPolicy();
    return () => {
      cancelled = true;
    };
  }, [publicActorRef, publicCall]);

  useEffect(() => {
    let cancelled = false;

    const bootstrapAfterAuth = async () => {
      if (!auth.isAuthenticated || !actorRef || !auth.principal) return;
      setIsBootstrapping(true);
      setAuthError(null);

      try {
        const registerValue = await (actorRef.actor as any).register_user({
          display_name: [],
          invite_code: pendingInviteCodeRef.current
            ? [pendingInviteCodeRef.current]
            : [],
        });
        unwrapApiResult(registerValue);
        if (cancelled) return;
        await refreshWallets();
        if (cancelled) return;
        pendingInviteCodeRef.current = "";
        setInviteCodeState("");
      } catch (error) {
        if (cancelled) return;
        setAuthError(errorMessage(error));
        await auth.logout();
        setWallets([]);
        setSelectedWalletIdState(null);
      } finally {
        if (!cancelled) {
          setIsBootstrapping(false);
        }
      }
    };

    bootstrapAfterAuth();

    return () => {
      cancelled = true;
    };
  }, [auth.isAuthenticated, auth.logout, auth.principal, actorRef, refreshWallets]);

  const login = useCallback(async () => {
    setAuthError(null);
    await auth.login();
  }, [auth.login]);

  const logout = useCallback(async () => {
    await auth.logout();
    setWallets([]);
    setSelectedWalletIdState(null);
    pendingInviteCodeRef.current = "";
    setInviteCodeState("");
    setAuthError(null);
  }, [auth.logout]);

  const setInviteCode = useCallback((value: string) => {
    pendingInviteCodeRef.current = value.trim();
    setInviteCodeState(value);
  }, []);

  const selectedWallet = useMemo(
    () =>
      wallets.find((wallet) => wallet.wallet_id === selectedWalletIdState) ?? null,
    [wallets, selectedWalletIdState]
  );

  const isInitializing =
    auth.isInitializing || !isSignupPolicyLoaded || isBootstrapping;

  return (
    <WalletContext.Provider
      value={{
        identity: auth.identity,
        principal: auth.principal,
        isAuthenticated: auth.isAuthenticated,
        isInitializing,
        isSignupInviteRequired,
        inviteCode,
        authError,
        wallets,
        selectedWalletId: selectedWalletIdState,
        selectedWallet,
        setInviteCode,
        setSelectedWalletId,
        login,
        logout,
        refreshWallets,
        call,
      }}
    >
      {children}
    </WalletContext.Provider>
  );
}

export function useWallet(): WalletContextType {
  const ctx = useContext(WalletContext);
  if (!ctx) throw new Error("useWallet must be used within WalletProvider");
  return ctx;
}
