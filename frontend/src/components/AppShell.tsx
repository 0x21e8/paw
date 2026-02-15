import React from "react";
import { NavLink, Outlet } from "react-router-dom";
import { useWallet } from "../lib/AuthContext";
import { truncate } from "../lib/format";
import {
  LogoMark,
  IconDashboard,
  IconShield,
  IconWallet,
  IconCheck,
  IconList,
  IconLogout,
} from "./Icons";

export function AppShell() {
  const {
    principal,
    logout,
    selectedWalletId,
    setSelectedWalletId,
    wallets,
  } = useWallet();

  return (
    <div className="app-shell">
      <nav className="sidebar">
        <div className="sidebar-logo">
          <LogoMark />
          <span>Agent Wallet</span>
        </div>

        <div style={{ marginBottom: "var(--space-3)" }}>
          <div className="sidebar-section-label" style={{ paddingTop: 0 }}>
            Active Wallet
          </div>
          <select
            className="form-input"
            value={selectedWalletId ?? ""}
            onChange={(event) =>
              setSelectedWalletId(event.target.value ? event.target.value : null)
            }
            style={{ width: "100%", fontFamily: "var(--font-display)" }}
          >
            {wallets.length === 0 && <option value="">No wallets</option>}
            {wallets.map((wallet: any) => (
              <option key={wallet.wallet_id} value={wallet.wallet_id}>
                {wallet.label}
              </option>
            ))}
          </select>
        </div>

        <div className="sidebar-section-label">Overview</div>
        <NavLink
          to="/"
          end
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconDashboard />
          Dashboard
        </NavLink>

        <div className="sidebar-section-label">Management</div>
        <NavLink
          to="/policies"
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconShield />
          Policies
        </NavLink>
        <NavLink
          to="/wallets"
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconWallet />
          Wallets
        </NavLink>
        <NavLink
          to="/requests"
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconList />
          Requests
        </NavLink>
        <NavLink
          to="/approvals"
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconCheck />
          Approvals
        </NavLink>
        <NavLink
          to="/audit"
          className={({ isActive }) =>
            `sidebar-link ${isActive ? "active" : ""}`
          }
        >
          <IconList />
          Audit Trail
        </NavLink>

        <div className="sidebar-footer">
          {principal && (
            <div className="sidebar-principal" title={principal}>
              {truncate(principal, 8, 5)}
            </div>
          )}
          <button className="sidebar-link" onClick={logout}>
            <IconLogout />
            Sign out
          </button>
        </div>
      </nav>

      <main className="main-content">
        <Outlet />
      </main>
    </div>
  );
}
