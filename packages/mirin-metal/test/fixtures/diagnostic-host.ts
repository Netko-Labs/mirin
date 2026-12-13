#!/usr/bin/env bun
// A host that reports its version then exits unexpectedly. Its private
// event data and stderr text must stay out of both diagnostic surfaces.
console.log(
  JSON.stringify({
    type: "protocol",
    nodeId: "root",
    patches: 1,
    hostVersion: "0.4.9-alpha.2",
  }),
);
console.error("private error details");

if (process.env.MIRIN_METAL_TRACE === "1" && process.env.TEST_INTERACTION === "1") {
  console.log(
    JSON.stringify({
      type: "change",
      nodeId: "23",
      value: "private edit",
      bounds: { x: 5, y: 6, width: 120, height: 40, extra: "private metadata" },
    }),
  );
  // Acknowledge receipt before tracing the frame so each pipe's ordering
  // is deterministic even on a busy test machine.
  for await (const line of console) {
    if (line === '{"sim":{"kind":"layout"}}') {
      console.error(
        `[mirin-metal trace] ${Date.now()}.0 render 800x600 took 0.30ms, frame 1.25ms, retained subtrees 1 built`,
      );
      break;
    }
  }
}

process.exitCode = 42;
