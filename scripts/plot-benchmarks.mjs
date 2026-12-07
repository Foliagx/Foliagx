import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
const source = path.join(root, "docs", "benchmark-results.csv");
const outDir = path.join(root, "docs");
const engines = ["Swiftleaf", "pdf.js"];
const colors = { Swiftleaf: "#3b6ea5", "pdf.js": "#c4703a" };
const docLabels = { BoostedTree: "BoostedTree", Bishop: "Bishop", MongoDB: "MongoDB" };

function load() {
  const lines = fs.readFileSync(source, "utf8").trim().split(/\r?\n/);
  const header = lines[0].split(",");
  return lines.slice(1).map((line) => {
    const cells = line.split(",");
    const row = Object.fromEntries(header.map((key, index) => [key, cells[index]]));
    for (const key of ["median_ms", "p95_ms", "pages_per_second", "peak_rss_mb", "size_mb"]) {
      row[key] = Number(row[key]);
    }
    row.pages = Number(row.pages);
    return row;
  });
}

function niceMax(value) {
  const magnitude = 10 ** Math.floor(Math.log10(value));
  for (const step of [1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) {
    const candidate = step * magnitude;
    if (candidate >= value) return candidate;
  }
  return 10 * magnitude;
}

function esc(text) {
  return String(text).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;");
}

function chart(file, rows, title, metric, decimals) {
  const width = 780;
  const height = 360;
  const left = 74;
  const right = 24;
  const top = 56;
  const bottom = 74;
  const plotW = width - left - right;
  const plotH = height - top - bottom;
  const docs = [...new Set(rows.map((row) => row.document))];
  const topValue = niceMax(Math.max(...rows.map((row) => row[metric])) * 1.08);
  const ticks = 5;
  const parts = [
    `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" role="img" aria-label="${esc(title)}">`,
    '<style>text{font-family:"Segoe UI",Helvetica,Arial,sans-serif;fill:#333}.axis{stroke:#c9c9c9;stroke-width:1}.grid{stroke:#e6e6e6;stroke-width:1}.title{font-size:15px;font-weight:600}.label{font-size:12px}.small{font-size:11px;fill:#666}.value{font-size:11px;font-weight:600}</style>',
    `<rect width="${width}" height="${height}" fill="#ffffff"/>`,
    `<text class="title" x="${left}" y="28">${esc(title)}</text>`,
  ];
  for (let index = 0; index <= ticks; index += 1) {
    const value = (topValue * index) / ticks;
    const y = top + plotH - (plotH * index) / ticks;
    parts.push(`<line class="grid" x1="${left}" y1="${y.toFixed(1)}" x2="${left + plotW}" y2="${y.toFixed(1)}"/>`);
    const label = Math.abs(value) >= 10 ? value.toFixed(0) : value.toFixed(1);
    parts.push(`<text class="small" x="${left - 8}" y="${(y + 4).toFixed(1)}" text-anchor="end">${label}</text>`);
  }
  parts.push(`<line class="axis" x1="${left}" y1="${top + plotH}" x2="${left + plotW}" y2="${top + plotH}"/>`);
  parts.push(`<line class="axis" x1="${left}" y1="${top}" x2="${left}" y2="${top + plotH}"/>`);

  const groupW = plotW / docs.length;
  const barW = Math.min(44, groupW * 0.3);
  docs.forEach((doc, groupIndex) => {
    const groupRows = Object.fromEntries(rows.filter((row) => row.document === doc).map((row) => [row.engine, row]));
    const center = left + groupW * (groupIndex + 0.5);
    engines.forEach((engine, engineIndex) => {
      const row = groupRows[engine];
      if (!row) return;
      const value = row[metric];
      const barH = (plotH * value) / topValue;
      const x = center + (engineIndex - 0.5) * (barW + 8) - barW / 2;
      const y = top + plotH - barH;
      parts.push(`<rect x="${x.toFixed(1)}" y="${y.toFixed(1)}" width="${barW.toFixed(1)}" height="${barH.toFixed(1)}" rx="3" fill="${colors[engine]}"/>`);
      parts.push(`<text class="value" x="${(x + barW / 2).toFixed(1)}" y="${(y - 6).toFixed(1)}" text-anchor="middle">${value.toFixed(decimals)}</text>`);
    });
    const sample = groupRows[engines[0]];
    parts.push(`<text class="label" x="${center.toFixed(1)}" y="${(top + plotH + 20).toFixed(1)}" text-anchor="middle">${esc(docLabels[doc] ?? doc)}</text>`);
    parts.push(`<text class="small" x="${center.toFixed(1)}" y="${(top + plotH + 36).toFixed(1)}" text-anchor="middle">${sample.pages} pages, ${sample.size_mb.toFixed(1)} MB</text>`);
  });

  const legendX = width - right - 190;
  engines.forEach((engine, index) => {
    const x = legendX + index * 95;
    parts.push(`<rect x="${x}" y="14" width="12" height="12" rx="2" fill="${colors[engine]}"/>`);
    parts.push(`<text class="label" x="${x + 18}" y="24">${engine}</text>`);
  });
  parts.push("</svg>");
  fs.writeFileSync(file, `${parts.join("\n")}\n`);
}

const rows = load();
chart(path.join(outDir, "benchmark-render.svg"), rows, "Median page render time in ms (lower is better)", "median_ms", 2);
chart(path.join(outDir, "benchmark-memory.svg"), rows, "Peak resident memory for a full scroll in MB (lower is better)", "peak_rss_mb", 1);
