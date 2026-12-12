import { Link } from "@tanstack/react-router";
import { useSearchContext } from "fumadocs-ui/contexts/search";
import {
  ArrowRight,
  ArrowUpRight,
  Atom,
  Check,
  Copy,
  Cpu,
  PanelsTopLeft,
  RotateCcw,
  Search,
} from "lucide-react";
import { useState } from "react";
import { Code } from "@/components/code";
import { KomeWordmark } from "@/components/kome";
import { counter } from "@/generated/samples";
import { repository } from "@/shared/site";

const features = [
  {
    icon: Atom,
    title: "Write React",
    body: "Use JSX, hooks, and state with native views, text, and input controls.",
    page: "primitives",
  },
  {
    icon: Cpu,
    title: "Render on the GPU",
    body: "Bun runs your code. A Rust host draws each window with the sumi engine.",
    page: "runtime",
  },
  {
    icon: PanelsTopLeft,
    title: "Bring your components",
    body: "Style accessible buttons, menus, and dialogs with objects or Tailwind classes.",
    page: "metal-ui",
  },
];

function Header() {
  const { hotKey, setOpenSearch } = useSearchContext();
  return (
    <header className="metal-header metal-width">
      <Link to="/" aria-label="Mirin Metal home">
        <KomeWordmark />
      </Link>
      <nav aria-label="Main">
        <Link to="/docs/$" params={{ _splat: "" }}>
          Docs
        </Link>
        <Link to="/docs/$" params={{ _splat: "metal-ui" }}>
          Metal UI
        </Link>
        <Link to="/docs/$" params={{ _splat: "examples" }}>
          Examples
        </Link>
      </nav>
      <button
        type="button"
        className="metal-search"
        aria-label="Search docs"
        onClick={() => setOpenSearch(true)}
      >
        <Search size={16} /> <span>Search docs</span>
        {hotKey.map(({ display, key }) => (
          <kbd key={String(key)}>{display}</kbd>
        ))}
      </button>
      <a href={repository}>
        <span className="sr-only">Mirin on GitHub</span>
        <svg width="23" height="23" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
          <path d="M12 .3a12 12 0 0 0-3.8 23.4c.6.1.8-.3.8-.6v-2.3c-3.3.7-4-1.4-4-1.4-.5-1.4-1.3-1.7-1.3-1.7-1.1-.8.1-.8.1-.8 1.2.1 1.8 1.3 1.8 1.3 1.1 1.9 2.8 1.4 3.5 1 .1-.8.4-1.3.8-1.6-2.7-.3-5.5-1.3-5.5-5.9 0-1.3.5-2.4 1.3-3.2-.1-.3-.6-1.6.1-3.3 0 0 1-.3 3.3 1.2a11.5 11.5 0 0 1 6 0c2.3-1.5 3.3-1.2 3.3-1.2.7 1.7.2 3 .1 3.3a4.6 4.6 0 0 1 1.3 3.2c0 4.6-2.8 5.6-5.5 5.9.5.4.8 1.1.8 2.2v3.3c0 .3.2.7.8.6A12 12 0 0 0 12 .3Z" />
        </svg>
      </a>
    </header>
  );
}

const poses = ["byte", "hello", "dash", "guide", "ship"];

function KomeArt() {
  const [pose, setPose] = useState(0);
  return (
    <div className="metal-illustration">
      <img src="/kome/orbit.svg" width="540" height="460" alt="" />
      <button
        type="button"
        title="Change Kome’s pose"
        aria-label="Change Kome’s pose"
        onClick={() => setPose((current) => (current + 1) % poses.length)}
      >
        <img
          key={pose}
          width="320"
          height="320"
          src={`/kome/${poses[pose]}.svg`}
          alt={`Kome, the rice bowl mascot: ${poses[pose]}`}
        />
      </button>
    </div>
  );
}

function CounterExample() {
  const [count, setCount] = useState(0);
  const [copyLabel, setCopyLabel] = useState("Copy");
  async function copy() {
    try {
      await navigator.clipboard.writeText(counter);
      setCopyLabel("Copied");
    } catch {
      setCopyLabel("Select code to copy");
    }
    setTimeout(() => setCopyLabel("Copy"), 2200);
  }

  return (
    <section className="metal-example metal-width" id="example" aria-labelledby="example-title">
      <div className="metal-section-heading">
        <h2 id="example-title">One component, one window.</h2>
        <Link to="/docs/$" params={{ _splat: "first-window" }}>
          Run it locally <ArrowRight size={18} />
        </Link>
      </div>
      <div className="metal-split">
        <div className="metal-editor">
          <div className="metal-toolbar">
            <span>counter.tsx</span>
            <button type="button" onClick={copy} aria-live="polite">
              {copyLabel === "Copied" ? <Check size={15} /> : <Copy size={15} />} {copyLabel}
            </button>
          </div>
          <Code />
        </div>
        <div className="metal-preview">
          <div className="metal-toolbar">
            <span>Interactive preview</span>
            <button type="button" onClick={() => setCount(0)}>
              <RotateCcw size={15} /> Reset
            </button>
          </div>
          <div className="metal-window">
            <div>Counter</div>
            <output aria-live="polite">Count: {count}</output>
            <button type="button" onClick={() => setCount(count + 1)}>
              Add one
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

export function Landing(): React.JSX.Element {
  return (
    <div className="metal-home">
      <Header />
      <main>
        <section className="metal-hero metal-width">
          <div>
            <Link className="metal-status" to="/docs/$" params={{ _splat: "platform-support" }}>
              <span>Alpha</span> Linux first <ArrowUpRight size={15} />
            </Link>
            <h1>
              React for the
              <br />
              <em>native</em> desktop.
            </h1>
            <p>
              Build desktop apps with React and Bun. Mirin Metal draws your UI directly on the GPU
              with Rust. No webview required.
            </p>
            <div className="metal-actions">
              <Link className="metal-primary" to="/docs/$" params={{ _splat: "quickstart" }}>
                Get started <ArrowRight size={19} />
              </Link>
              <a href="#example">
                See the code <span aria-hidden="true">&lt;/&gt;</span>
              </a>
            </div>
          </div>
          <KomeArt />
        </section>

        <div className="metal-features metal-width">
          {features.map(({ icon: Icon, title, body, page }) => (
            <Link key={page} to="/docs/$" params={{ _splat: page }}>
              <Icon size={29} strokeWidth={1.7} aria-hidden="true" />
              <h2>
                {title} <ArrowUpRight size={17} />
              </h2>
              <p>{body}</p>
            </Link>
          ))}
        </div>
        <CounterExample />
        <section className="metal-next metal-width">
          <img src="/kome/guide.svg" width="134" height="134" loading="lazy" alt="" />
          <div>
            <h2>Start with a window.</h2>
            <p>Build the host, run the counter, then make it your own.</p>
          </div>
          <Link className="metal-primary" to="/docs/$" params={{ _splat: "quickstart" }}>
            Quickstart <ArrowRight size={19} />
          </Link>
        </section>
      </main>
      <footer className="metal-width">
        <KomeWordmark />
        <a href={repository}>GitHub</a>
        <a href="/llms.txt">llms.txt</a>
        <Link to="/docs/$" params={{ _splat: "platform-support" }}>
          Platform support
        </Link>
      </footer>
    </div>
  );
}
