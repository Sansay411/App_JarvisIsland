// Shared accessible chart wrapper for SVG visualizations.
// Wraps the visual SVG in <figure> with <figcaption>, hides the decorative SVG
// from assistive technologies via aria-hidden="true", and renders a visually
// hidden semantic <table> or <ol> exposing all data series, values, or flow edges.

import type { ReactNode } from "react";

export interface ChartTableData {
  kind: "table";
  caption: string;
  headers: string[];
  rows: string[][];
}

export interface ChartListData {
  kind: "list";
  label: string;
  items: string[];
}

export type ChartFallbackData = ChartTableData | ChartListData;

export interface AccessibleChartFigureProps {
  /** Class name applied to the outer <figure>. */
  className?: string;
  /** Accessible caption text used when no visible caption slot is provided. */
  caption: string;
  /** Optional visible header rendered inside <figcaption> (e.g. chart title + unit). */
  visibleCaption?: ReactNode;
  /** Optional legend or controls rendered between caption and SVG. */
  beforeVisual?: ReactNode;
  /** Semantic screen-reader-only data table or ordered list. */
  data: ChartFallbackData;
  /** Visual SVG chart (marked aria-hidden="true" by this wrapper). */
  children: ReactNode;
}

export function AccessibleChartFigure({
  className,
  caption,
  visibleCaption,
  beforeVisual,
  data,
  children,
}: AccessibleChartFigureProps) {
  return (
    <figure className={className}>
      {visibleCaption ? (
        <figcaption>{visibleCaption}</figcaption>
      ) : (
        <figcaption className="sr-only">{caption}</figcaption>
      )}
      {beforeVisual}
      <div aria-hidden="true">{children}</div>
      {data.kind === "table" ? (
        <table className="sr-only">
          <caption>{data.caption}</caption>
          <thead>
            <tr>
              {data.headers.map((h, i) => (
                <th key={i} scope="col">
                  {h}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {data.rows.map((row, ri) => (
              <tr key={ri}>
                {row.map((cell, ci) =>
                  ci === 0 ? (
                    <th key={ci} scope="row">
                      {cell}
                    </th>
                  ) : (
                    <td key={ci}>{cell}</td>
                  ),
                )}
              </tr>
            ))}
          </tbody>
        </table>
      ) : (
        <div className="sr-only">
          <ol aria-label={data.label}>
            {data.items.map((item, idx) => (
              <li key={idx}>{item}</li>
            ))}
          </ol>
        </div>
      )}
    </figure>
  );
}
