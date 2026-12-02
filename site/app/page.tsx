// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import Logo from "@/components/Logo";
import { REPO_URL, SITE_TAGLINE } from "@/lib/config";
import { findDocByFile, requireRoute } from "@/lib/docs";
import { headingLink } from "@/lib/markdown";

/** docs/design.md's principles ("원칙"), in its order, shortened to a name and one sentence. */
const PRINCIPLES: { name: string; text: string }[] = [
  {
    name: "Content-first chrome",
    text: "By default the compositor draws only the bottom handle and the top bar, and both can be hidden; it draws no window decorations.",
  },
  {
    name: "Physical intuition",
    text: "Shell gestures follow the finger one to one and can be caught again mid-animation; after release a spring carries on the finger's speed.",
  },
  {
    name: "Separate roles",
    text: "Work (the cell view), overview (managing open windows) and home (starting something new) show none of each other's elements once arrived.",
  },
  {
    name: "Logical directions",
    text: "Up, down, left and right follow the current screen rotation; no gesture is defined by physical direction.",
  },
  {
    name: "Consistent input",
    text: "The same number of fingers means the same thing over any app; conveniences that conflict with this are off until turned on.",
  },
  {
    name: "Configurable",
    text: "Behaviour, feel included, is open to configuration, every setting with a schema; the defaults are the product, complete without touching anything.",
  },
  {
    name: "Spatial stability",
    text: "What the user did not touch does not change: opening or closing a window leaves the other cells and their splits as they were.",
  },
  {
    name: "Thumb reach first",
    text: "Frequent shell actions can start where the thumbs reach while both hands hold the device; actions that need a hand to move are the rare ones.",
  },
];

/** A card of the "Documentation" section: a rendered document. */
interface Card {
  file: string;
  name: string;
  text: string;
}

export default function Home() {
  const cards: Card[] = [
    { file: "docs/design.md", name: "Design", text: "The principles and a map of the design documents." },
    { file: "docs/architecture.md", name: "Architecture", text: "Crates, the compositor's layers, the state model." },
    { file: "docs/testing.md", name: "Testing", text: "What to check a change with, and how to use those tools." },
    { file: "docs/install.md", name: "Install", text: "Debian/Ubuntu and NixOS." },
    { file: "AGENTS.md", name: "AGENTS.md", text: "Rules for agents working in this repository." },
  ];
  const korean = findDocByFile("README.ko.md");

  return (
    <main id="main" className="home">
      <section className="hero" aria-labelledby="hero-title">
        <p className="eyebrow">Desktop environment · Wayland · Smithay (Rust) · GPL-3.0-or-later</p>
        <h1 id="hero-title">subline</h1>
        <p className="tagline">{SITE_TAGLINE}</p>
        <p className="lead">
          subline is a touch-first desktop environment for Linux on Wayland. The compositor, the window manager and the
          shell (top bar, dock, home, overview, on-screen keyboard, lock screen) are one program, with a settings app
          beside it. It holds firm opinions on how a screen is shared: windows live on a grid of screen-sized cells and
          tile the cell they are in, nothing floats, and what you did not move stays where it was. Shell gestures follow
          the finger one to one and can be caught again mid-animation. It is built on{" "}
          <a href="https://github.com/Smithay/smithay">Smithay</a> (Rust).
        </p>
        <figure className="hero-mark" aria-hidden="true">
          <Logo size={256} />
        </figure>
        <div className="status-badge" role="note">
          <span className="status-dot" aria-hidden="true" />
          <div>
            <strong>A personal, experimental project:</strong> one person builds it for their own devices. The config
            format and the IPC change without notice. The documentation is in Korean
            {korean && (
              <>
                {" "}
                (<Link href={korean.route}>README in Korean</Link>)
              </>
            )}
            .
          </div>
        </div>
        <div className="cta">
          <Link className="button primary" href="/docs/">
            Read the docs
          </Link>
          <Link className="button" href={requireRoute("docs/install.md")}>
            Install
          </Link>
          <a className="button" href={REPO_URL}>
            Source on GitHub
          </a>
        </div>
      </section>

      <section aria-labelledby="principles-title" className="section">
        <div className="section-head">
          <h2 id="principles-title" className="section-title">
            Principles
          </h2>
          <Link href={headingLink("docs/design.md", /^원칙$/)}>In the design document →</Link>
        </div>
        <p className="muted">What decides when decisions conflict.</p>
        <ol className="principles">
          {PRINCIPLES.map((p) => (
            <li key={p.name}>
              <strong>{p.name}</strong>
              <span>{p.text}</span>
            </li>
          ))}
        </ol>
      </section>

      <section aria-labelledby="devices-title" className="section">
        <h2 id="devices-title" className="section-title">
          Devices
        </h2>
        <p className="muted">
          It is made for an 8.8-inch tablet, the Lenovo Legion Tab Y700 (5th gen, Y705). It is also used on 2-in-1s
          like the Surface Pro, and on desktops with a keyboard, a mouse and several monitors.
        </p>
      </section>

      <section aria-labelledby="docs-title" className="section">
        <h2 id="docs-title" className="section-title">
          Documentation
        </h2>
        <ul className="tree">
          {cards.map((c) => (
            <li key={c.file}>
              <Link href={requireRoute(c.file)}>
                <code>{c.name}</code>
                <span>{c.text}</span>
              </Link>
            </li>
          ))}
        </ul>
        <p className="muted">
          Building: <Link href={headingLink("README.md", /^build$/i)}>in the README</Link>.
        </p>
      </section>
    </main>
  );
}
