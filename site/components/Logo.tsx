// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim

// The project's mark: a grid of three by three cells with one line running across it, a sub line
// beside the main one. app/icon.svg is the same drawing on a coloured square.
export default function Logo({ size = 24 }: { size?: number }) {
  return (
    <svg aria-hidden="true" viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="3" width="18" height="18" rx="2.2" />
      <path d="M9 3v18M15 3v18M3 9h18M3 15h18" strokeWidth="1.1" opacity="0.6" />
      <path d="M1.5 18.5L22.5 5.5" strokeWidth="2.4" />
    </svg>
  );
}
