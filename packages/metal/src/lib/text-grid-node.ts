/** A `<TextGrid>` as its node in the JSON tree (crates/mirin-metal `text_grid.rs`). */

import type { Color, TextGridSpan } from "../types.ts";
import type { TextGridInstance } from "./instances.ts";
import { wireCount } from "./wire.ts";

export interface TextGridNode {
  type: "textgrid";
  props: {
    id?: string;
    columns: number;
    cellWidth: number;
    cellHeight: number;
    size?: number;
    color?: Color;
    lines: GridSpanNode[][];
    opacity?: number;
  };
}

interface GridSpanNode {
  x: number;
  width: number;
  text: string;
  color?: Color;
  background?: Color;
  bold?: boolean;
  italic?: boolean;
  underline?: TextGridSpan["underline"];
  underlineColor?: Color;
  lineThrough?: boolean;
  opacity?: number;
}

export function serializeTextGrid(
  instance: TextGridInstance,
  id: string | undefined,
): TextGridNode {
  const p = instance.props;
  // A busy grid sends thousands of spans per commit. Size each row
  // once and call the converter directly in the compiled driver.
  const lines: GridSpanNode[][] = [];
  for (const spans of p.lines) {
    const line = new Array<GridSpanNode>(spans.length);
    let index = 0;
    for (const span of spans) line[index++] = gridSpan(span);
    lines.push(line);
  }
  const props: TextGridNode["props"] = {
    ...(id === undefined ? {} : { id }),
    columns: wireCount(p.columns) ?? 0,
    cellWidth: p.cellWidth,
    cellHeight: p.cellHeight,
    lines,
  };
  if (p.fontSize !== undefined) props.size = p.fontSize;
  if (p.color) props.color = p.color;
  if (p.opacity !== undefined) props.opacity = p.opacity;
  return { type: "textgrid", props };
}

function gridSpan(span: TextGridSpan): GridSpanNode {
  const node: GridSpanNode = {
    x: wireCount(span.x) ?? 0,
    width: wireCount(span.width) ?? 0,
    text: span.text,
  };
  if (span.color) node.color = span.color;
  if (span.backgroundColor) node.background = span.backgroundColor;
  if (span.bold) node.bold = true;
  if (span.italic) node.italic = true;
  if (span.underline) node.underline = span.underline;
  if (span.underlineColor) node.underlineColor = span.underlineColor;
  if (span.lineThrough) node.lineThrough = true;
  if (span.opacity !== undefined) node.opacity = span.opacity;
  return node;
}
