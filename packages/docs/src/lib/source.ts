import { loader } from "fumadocs-core/source";
import { lucideIconsPlugin } from "fumadocs-core/source/lucide-icons";
import { defineDocs } from "fumadocs-mdx/macro";
import { docsRoute } from "./shared";

export const docs = defineDocs({
  dir: "content/docs",
  docs: {
    async: true,
    postprocess: {
      includeProcessedMarkdown: true,
    },
  },
});

export const source = loader({
  source: docs.toFumadocsSource(),
  baseUrl: docsRoute,
  plugins: [lucideIconsPlugin()],
});

export async function getLLMText(page: (typeof source)["$inferPage"]): Promise<string> {
  const entry = docs.getPage(page.path);
  if (!entry) throw new Error(`Unknown page: ${page.path}`);
  const processed = await entry.getText("processed");

  return `# ${page.data.title} (${page.url})

${processed}`;
}
