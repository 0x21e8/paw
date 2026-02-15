import { useState, useEffect, useCallback } from "react";
import { AuthClient } from "@icp-sdk/auth/client";
import type { Identity } from "@icp-sdk/core/agent";
import { II_URL } from "../lib/config";

interface AuthState {
  authClient: AuthClient | null;
  identity: Identity | null;
  principal: string | null;
  isAuthenticated: boolean;
  isInitializing: boolean;
}

export function useAuth() {
  const [state, setState] = useState<AuthState>({
    authClient: null,
    identity: null,
    principal: null,
    isAuthenticated: false,
    isInitializing: true,
  });

  useEffect(() => {
    AuthClient.create({
      idleOptions: {
        idleTimeout: 1000 * 60 * 30, // 30 min
        disableDefaultIdleCallback: true,
      },
    }).then(async (client) => {
      const isAuth = await client.isAuthenticated();
      if (isAuth) {
        const identity = client.getIdentity();
        setState({
          authClient: client,
          identity,
          principal: identity.getPrincipal().toText(),
          isAuthenticated: true,
          isInitializing: false,
        });
      } else {
        setState((s) => ({
          ...s,
          authClient: client,
          isInitializing: false,
        }));
      }
    });
  }, []);

  const login = useCallback(async () => {
    const { authClient } = state;
    if (!authClient) return;

    await authClient.login({
      identityProvider: II_URL,
      maxTimeToLive: BigInt(7 * 24 * 60 * 60 * 1_000_000_000), // 7 days
      onSuccess: () => {
        const identity = authClient.getIdentity();
        setState((s) => ({
          ...s,
          identity,
          principal: identity.getPrincipal().toText(),
          isAuthenticated: true,
        }));
      },
      onError: (error) => {
        console.error("Login failed:", error);
      },
    });
  }, [state.authClient]);

  const logout = useCallback(async () => {
    const { authClient } = state;
    if (!authClient) return;
    await authClient.logout();
    setState((s) => ({
      ...s,
      identity: null,
      principal: null,
      isAuthenticated: false,
    }));
  }, [state.authClient]);

  return {
    ...state,
    login,
    logout,
  };
}
