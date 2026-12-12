import { counterHtml } from "@/generated/samples";

/**
 * A pre-highlighted code sample.
 *
 * Highlighting happens in `scripts/highlight-samples.ts`, so Shiki never
 * reaches the client. The HTML is generated from our own source, not user
 * input.
 */
export function Code(): React.JSX.Element {
  return (
    <div
      className="metal-code"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: build-time output of our own samples
      dangerouslySetInnerHTML={{ __html: counterHtml }}
    />
  );
}
