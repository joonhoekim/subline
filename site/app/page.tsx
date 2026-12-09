// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Joonhoe Kim
import Link from "next/link";
import Logo from "@/components/Logo";
import Figure from "@/components/Figure";
import Show from "@/components/show/Show";
import { SITE_TAGLINE } from "@/lib/config";
import SiteHeader from "@/components/SiteHeader";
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

/** The three ideas that set subline apart, each with a drawing and the document that explains it. */
const IDEAS: { name: string; text: string; link: string; file: string; figure: string }[] = [
  {
    name: "Windows on a grid",
    text: "The screen is one cell of a grid of screen-sized cells. A new window splits the cell you are in; nothing floats, and the other cells stay as they were.",
    link: "Why a grid",
    file: "docs/design/why-grid.md",
    figure: "grid",
  },
  {
    name: "Gestures that follow the finger",
    text: "Three fingers pull the next cell in one to one; let go halfway and it springs back, so a glance costs nothing. Frequent actions start where the thumbs reach.",
    link: "Gestures",
    file: "docs/design/gestures.en.md",
    figure: "swipe",
  },
  {
    name: "One program",
    text: "Compositor, window manager and shell (top bar, dock, home, overview, on-screen keyboard, lock screen) are one program, with a settings app beside it.",
    link: "Architecture",
    file: "docs/architecture.en.md",
    figure: "one-program",
  },
];

/** The "Start here" links. */
const DOCS: { file: string; name: string; text: string }[] = [
  { file: "docs/install.en.md", name: "Install", text: "Debian/Ubuntu and NixOS" },
  { file: "docs/story.en.md", name: "Story", text: "Why subline exists: a tablet after mainline" },
  { file: "docs/design.en.md", name: "Design", text: "Principles and a map of the design documents" },
  { file: "docs/architecture.en.md", name: "Architecture", text: "Crates, layers, the state model" },
  { file: "docs/testing.en.md", name: "Testing", text: "What to check a change with" },
  { file: "AGENTS.md", name: "AGENTS.md", text: "Rules for agents in this repository" },
];

export default function Home() {
  const korean = findDocByFile("README.ko.md");

  return (
    <>
      <SiteHeader other={korean && { lang: "ko", route: korean.route }} />
      <main id="main" className="home">
        <section className="hero" aria-labelledby="hero-title">
          <p className="eyebrow">
            Desktop environment · Wayland<span className="wide-only"> · Smithay (Rust) · GPL-3.0-or-later</span>
          </p>
          <h1 id="hero-title">subline</h1>
          <p className="tagline">{SITE_TAGLINE}</p>
          <p className="lead">
            A desktop for Linux tablets and 2-in-1s. Windows tile a grid of screen-sized cells, and every shell gesture
            follows your finger.
          </p>
          <div className="cta">
            <Link className="button primary" href={requireRoute("docs/design/why-grid.en.md")}>
              Why a grid →
            </Link>
          </div>
          <p className="status-line">
            <span className="status-dot" aria-hidden="true" />
            <span>
              Personal and experimental: the config format and the IPC change without notice. The documentation is
              written in Korean and translated into English
              {korean && (
                <>
                  {" "}
                  (<Link href={korean.route}>README in Korean</Link>)
                </>
              )}
              .
            </span>
          </p>
          <figure className="hero-mark" aria-hidden="true">
            <Logo size={256} />
          </figure>
        </section>

        <section aria-labelledby="show-title" className="section show-section">
          <h2 id="show-title" className="section-title">
            See it move
          </h2>
          <Show />
        </section>

        <section aria-label="What it is" className="section ideas">
          {IDEAS.map(({ name, text, link, file, figure }) => (
            <article key={name} className="idea">
              <Figure name={figure} />
              <h2>{name}</h2>
              <p>{text}</p>
              <Link href={requireRoute(file)}>{link} →</Link>
            </article>
          ))}
        </section>

        <section aria-labelledby="principles-title" className="section">
          <div className="section-head">
            <h2 id="principles-title" className="section-title">
              Principles
            </h2>
            <Link href={headingLink("docs/design.en.md", /^Principles$/)}>In the design document →</Link>
          </div>
          <p className="muted">
            What decides when decisions conflict.<span className="narrow-only"> Swipe for all eight.</span>
          </p>
          <ol className="principles">
            {PRINCIPLES.map((p) => (
              <li key={p.name}>
                <strong>{p.name}</strong> <span>{p.text}</span>
              </li>
            ))}
          </ol>
        </section>

        <section aria-labelledby="start-title" className="section start">
          <h2 id="start-title" className="section-title">
            Start here
          </h2>
          <ul className="doc-links">
            {DOCS.map((d) => (
              <li key={d.file}>
                <Link href={requireRoute(d.file)}>{d.name}</Link>
                <span>{d.text}</span>
              </li>
            ))}
            <li>
              <Link href={headingLink("README.md", /^build$/i)}>Build</Link>
              <span>In the README</span>
            </li>
          </ul>
        </section>
      </main>
    </>
  );
}
