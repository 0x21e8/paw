import React from "react";

type P = React.SVGProps<SVGSVGElement>;

export const IconDashboard = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <rect x="1.5" y="1.5" width="5" height="5" rx="1" />
    <rect x="9.5" y="1.5" width="5" height="5" rx="1" />
    <rect x="1.5" y="9.5" width="5" height="5" rx="1" />
    <rect x="9.5" y="9.5" width="5" height="5" rx="1" />
  </svg>
);

export const IconShield = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <path d="M8 1.5L2.5 4v4c0 3.5 2.5 5.5 5.5 6.5 3-1 5.5-3 5.5-6.5V4L8 1.5z" />
  </svg>
);

export const IconUsers = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <circle cx="6" cy="5" r="2.5" />
    <path d="M1.5 14c0-2.5 2-4.5 4.5-4.5S10.5 11.5 10.5 14" />
    <circle cx="11.5" cy="5.5" r="2" />
    <path d="M14.5 14c0-2 -1.5-3.5-3-3.5" />
  </svg>
);

export const IconCheck = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <path d="M3 8.5l3 3 7-7" />
  </svg>
);

export const IconClock = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <circle cx="8" cy="8" r="6.5" />
    <path d="M8 4v4l3 2" />
  </svg>
);

export const IconList = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <path d="M2 4h12M2 8h12M2 12h12" />
  </svg>
);

export const IconPlus = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" {...p}>
    <path d="M8 3v10M3 8h10" />
  </svg>
);

export const IconCopy = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <rect x="5" y="5" width="8" height="8" rx="1" />
    <path d="M3 11V3h8" />
  </svg>
);

export const IconLogout = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <path d="M6 14H3V2h3M10.5 11.5L14 8l-3.5-3.5M6 8h8" />
  </svg>
);

export const IconX = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" {...p}>
    <path d="M4 4l8 8M12 4l-8 8" />
  </svg>
);

export const IconKey = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <circle cx="10" cy="6" r="3.5" />
    <path d="M7.5 8.5L2 14M4 12l2 2" />
  </svg>
);

export const IconWallet = (p: P) => (
  <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" strokeLinejoin="round" {...p}>
    <rect x="1.5" y="3.5" width="13" height="10" rx="1.5" />
    <path d="M1.5 7h13" />
    <circle cx="11.5" cy="10" r="1" fill="currentColor" stroke="none" />
  </svg>
);

export const LogoMark = (p: P) => (
  <svg viewBox="0 0 32 32" fill="none" {...p}>
    <rect width="32" height="32" rx="6" fill="#0A0A0B" />
    <path d="M8 12L16 8L24 12V20L16 24L8 20V12Z" stroke="#3CFFB4" strokeWidth="1.5" fill="none" />
    <circle cx="16" cy="16" r="3" fill="#3CFFB4" />
  </svg>
);
