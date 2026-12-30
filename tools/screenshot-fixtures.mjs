// Draws the files shown in the screenshots: two plots, a short paper and a
// Markdown note, all with made-up data. Rendered with headless Chrome.
import { spawn } from 'node:child_process';
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { pathToFileURL } from 'node:url';
import { connect, pageTargets, wait } from './screenshot-browser.mjs';

const PORT = 9378;

const hours = Array.from({ length: 193 }, (_, i) => i / 8);
// Latency that climbs and levels off, with a small ripple.
const run = (from, to, ripple) =>
  hours.map(
    (h) =>
      to -
      (to - from) * Math.exp(-h / 5.5) +
      ripple * Math.sin((2 * Math.PI * (h - 4.1)) / 3.6) * Math.min(1, h / 2),
  );
const series = {
  uncached: run(2.1, 5.18, 0.12),
  cached: run(1.7, 3.1, 0.08),
  baseline: run(3.1, 5.15, 0.11),
  readahead: run(2.18, 3.18, 0.08),
};
const curve = (points) => `M${points.join('L')}`;

function plot({
  width,
  height,
  left,
  right,
  top,
  bottom,
  font,
  stroke,
  lines,
  xlabel,
  legend,
  grid,
}) {
  const x = (hour) => left + (hour / 24) * (right - left);
  const y = (value) => bottom - (value / 6) * (bottom - top);
  const text = (tx, ty, value, extra = '') =>
    `<text x="${tx}" y="${ty}" font-size="${font}" text-anchor="middle" ${extra}>${value}</text>`;
  let svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}" font-family="'DejaVu Sans', Verdana, sans-serif" fill="#111">`;
  svg += `<rect width="${width}" height="${height}" fill="#fff"/>`;
  if (grid)
    for (let v = 1; v <= 6; v++)
      svg += `<path d="M${left} ${y(v)}H${right}" stroke="#ddd" stroke-width="1.5" fill="none"/>`;
  svg += `<path d="M${left} ${top}V${bottom}H${right}" stroke="#111" stroke-width="2" fill="none"/>`;
  for (let v = 0; v <= 6; v++) {
    svg += `<path d="M${left - font / 4} ${y(v)}H${left}" stroke="#111" stroke-width="2"/>`;
    svg += text(left - font * 0.75, y(v) + font * 0.36, v);
  }
  for (let h = 0; h <= 20; h += 5) {
    svg += `<path d="M${x(h)} ${bottom}v${font / 4}" stroke="#111" stroke-width="2"/>`;
    svg += text(x(h), bottom + font * 1.1, h);
  }
  svg += text((left + right) / 2, bottom + font * 2.35, xlabel);
  const middle = (top + bottom) / 2;
  svg += text(
    font * 1.55,
    middle,
    'Read latency (ms)',
    `transform="rotate(-90 ${font * 1.55} ${middle})"`,
  );
  for (const line of lines)
    svg += `<path d="${curve(hours.map((h, i) => [x(h), y(series[line.data][i])]))}" stroke="${line.color}" stroke-width="${stroke}" fill="none"/>`;
  const { at, w, frame } = legend;
  const [lx, ly] = at;
  const row = font * 1.45;
  if (frame)
    svg += `<rect x="${lx}" y="${ly}" width="${w}" height="${row * lines.length + font * 0.5}" rx="8" fill="#fff" fill-opacity="0.93" stroke="#ccc" stroke-width="3"/>`;
  lines.forEach((line, i) => {
    const cy = ly + font * 0.25 + row * (i + 0.5);
    svg += `<path d="M${lx + font * 0.4} ${cy}h${font * 1.6}" stroke="${line.color}" stroke-width="${stroke}"/>`;
    svg += `<text x="${lx + font * 2.6}" y="${cy + font * 0.36}" font-size="${font}">${line.name}</text>`;
  });
  return `${svg}</svg>`;
}

const red = '#a63a40';
const teal = '#147c68';
const cache = (at) =>
  plot({
    width: 1800,
    height: 1120,
    left: 144,
    right: 1757,
    top: 62,
    bottom: 962,
    font: 40,
    stroke: 6,
    lines: [
      { name: 'Without cache', data: 'uncached', color: red },
      { name: 'With cache', data: 'cached', color: teal },
    ],
    xlabel: 'Hour of day',
    legend: { at, w: 450, frame: true },
  });
const figure = plot({
  width: 1224,
  height: 714,
  left: 97,
  right: 1196,
  top: 38,
  bottom: 608,
  font: 26,
  stroke: 4,
  lines: [
    { name: 'Baseline', data: 'baseline', color: red },
    { name: 'With readahead', data: 'readahead', color: teal },
  ],
  xlabel: 'Time (h)',
  legend: { at: [878, 510], w: 300 },
  grid: true,
});
const paperFigure = plot({
  width: 1224,
  height: 560,
  left: 97,
  right: 1196,
  top: 20,
  bottom: 462,
  font: 26,
  stroke: 4,
  lines: [{ name: 'Baseline', data: 'baseline', color: '#222' }],
  xlabel: 'Time (h)',
  legend: { at: [990, 385], w: 200 },
  grid: true,
}).replace('<svg ', '<svg style="width:100%;height:auto" ');

const paper = `<!doctype html><meta charset="utf-8"><title>Read Latency Under a Growing Working Set</title>
<style>
  body { font: 12pt/1.55 'Times New Roman', serif; margin: 0; text-align: justify; }
  h1 { font-size: 19pt; text-align: center; margin: 0 0 18pt; }
  h2 { font-size: 15pt; margin: 18pt 0 8pt; }
  h3 { font-size: 13pt; margin: 14pt 0 6pt; }
  figure { margin: 14pt 0; }
  figcaption { text-align: center; font-size: 10.5pt; margin-top: 6pt; }
  .page { break-before: page; }
</style>
<h1>Read Latency Under a Growing Working Set</h1>
<h2>Abstract</h2>
<p>We follow read latency on one storage node for a day while its working set grows past the size of memory. The tail rises first and the mean follows hours later.</p>
<h2>1 Introduction</h2>
<p>A cache that fits the working set hides the cost of the device below it. Once the working set no longer fits, some reads pay that cost, and the share of such reads decides how the latency looks from outside.</p>
<p>This note measures that change on synthetic data. It is a sample document for trying a viewer, not a study of a real system.</p>
<h2 class="page">2 Results</h2>
<p>Figure 1 shows read latency over 24 hours. Latency climbs, then levels off by evening.</p>
<figure>${paperFigure}<figcaption><b>Figure 1.</b> Read latency over one day (synthetic data).</figcaption></figure>
<h3>2.1 What changes during the day</h3>
<p>Early in the run most reads are served from memory. As the working set grows, evictions begin and the tail moves first. The mean follows several hours later, which is why alerts based on averages arrive late.</p>
<h3>2.2 Limits</h3>
<p>One node, one workload and one day of data. None of the numbers here should be carried to another system.</p>`;

const notes = `# Readahead experiment

We compared the baseline with a simple readahead policy on one storage node. Full numbers are in [results.csv](results.csv).

## Setup

| Setting  | Baseline | With readahead |
| -------- | -------- | -------------- |
| Window   | none     | 4 MiB          |
| Clients  | 1        | 1              |
| Duration | 24 h     | 24 h           |

## Reproduce

\`\`\`python
from pathlib import Path

def load(run: str) -> list[float]:
    """Read one latency sample per line, in milliseconds."""
    text = Path("runs", run).read_text()
    return [float(line) for line in text.splitlines()]
\`\`\`
`;

export async function drawFixtures(out, profile) {
  for (const dir of ['hero', 'figure'])
    mkdirSync(join(out, dir), { recursive: true });
  const chrome = spawn(
    process.env.CHROME_PATH ??
      'C:/Program Files/Google/Chrome/Application/chrome.exe',
    [
      '--headless=new',
      `--remote-debugging-port=${PORT}`,
      '--hide-scrollbars',
      `--user-data-dir=${profile}`,
      'about:blank',
    ],
  );
  const [target] = await pageTargets(PORT, 1);
  const { send, close } = await connect(target);
  const load = async (name, html) => {
    const file = join(out, `${name}.html`);
    writeFileSync(file, html);
    await send('Page.navigate', { url: pathToFileURL(file).href });
    await wait(900);
  };
  for (const [name, svg, width, height] of [
    ['hero/latency-before', cache([1297, 64]), 1800, 1120],
    ['hero/latency-after', cache([1290, 802]), 1800, 1120],
    ['figure/latency', figure, 1224, 714],
  ]) {
    await send('Emulation.setDeviceMetricsOverride', {
      width,
      height,
      deviceScaleFactor: 1,
      mobile: false,
    });
    await load(name, `<!doctype html><body style="margin:0">${svg}`);
    const shot = await send('Page.captureScreenshot');
    writeFileSync(join(out, `${name}.png`), Buffer.from(shot.data, 'base64'));
  }
  await load('paper', paper);
  const pdf = await send('Page.printToPDF', {
    paperWidth: 8.5,
    paperHeight: 11,
    marginTop: 1,
    marginBottom: 1,
    marginLeft: 1,
    marginRight: 1,
    printBackground: true,
    generateTaggedPDF: true,
    generateDocumentOutline: true,
  });
  writeFileSync(join(out, 'paper.pdf'), Buffer.from(pdf.data, 'base64'));
  writeFileSync(join(out, 'notes.md'), notes);
  writeFileSync(
    join(out, 'results.csv'),
    'hour,baseline,readahead\n0,3.1,2.18\n',
  );
  // The first version of the plot; the second is what the agent "rebuilds".
  copyFileSync(
    join(out, 'hero/latency-before.png'),
    join(out, 'hero/latency.png'),
  );
  await send('Browser.close').catch(() => {});
  close();
  chrome.kill();
}
