#!/usr/bin/env node
// Builds chrome://pegboard's React files from src/ into ../pegboard/webui/resources/react/,
// which is committed: cargo and GN run no Node.
//
//   node build.mjs            writes them
//   node build.mjs --check    builds and compares; fails when the committed ones differ
//
//   ui_vendor.js   React and the parts of @develma/ui that are used (src/vendor.ts), minified
//   pilot.js       this repository's own code, not minified
//   replay.js      the loopback replay page's (crates/pegboard-core, the feature react-replay)
//   replay.html    its page, from the one it has now
//   pilot.css      @develma/ui's styles, brand.css and the places in src/pilot.css
//   index.html     ../index.html with those styles, @develma/ui's attributes and src/shell.tsx's places
//   NOTICES.txt    the licenses of what ui_vendor.js and pilot.css carry (not a resource)
//   SOURCES        sha256 of the sources and of the files above (browser/scripts/test_webui_react.py
//                  compares them without Node)
import {createHash} from 'node:crypto';
import {existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {dirname, join, relative} from 'node:path';
import {fileURLToPath} from 'node:url';
import * as esbuild from 'esbuild';

const HERE = dirname(fileURLToPath(import.meta.url));
const RESOURCES = join(HERE, '../pegboard/webui/resources');
const OUT = join(RESOURCES, 'react');
const REPLAY = join(HERE, '../../crates/pegboard-core/src/recording/replay/assets/index.html');
const VENDORED = /^(react|react-dom|react-dom\/client|react\/jsx-runtime|@develma\/ui)$/;

// React's ways to turn a string into HTML, taken out: this page never uses them, and a view
// that starts to fails at once, also where Trusted Types are not enforced. Each piece must be
// found exactly as often as said here, so a new React stops the build until it is read again.
const HTML_SINKS = [
  // dangerouslySetInnerHTML, in an element and in a custom element.
  ['(domElement.innerHTML = key)', '(() => { throw Error("HTML strings are off in this build"); })()', 2],
  // <iframe srcDoc>, any case of it: the document is a string too.
  [
    'function setProp(domElement, tag, key, value, props, prevValue) {\n',
    'function setProp(domElement, tag, key, value, props, prevValue) {\n' +
      '  if (/^src.?doc$/i.test(key)) throw Error("HTML strings are off in this build");\n',
    1,
  ],
  // <script> made through a parsed string.
  [
    `nextResource.innerHTML = "<script>\\x3c/script>";`,
    'throw Error("script elements are off in this build");',
    1,
  ],
  // Custom elements set any property by its name, innerHTML too: none are used.
  [
    'function setPropOnCustomElement(domElement, tag, key, value, props, prevValue) {\n',
    'function setPropOnCustomElement(domElement, tag, key, value, props, prevValue) {\n' +
      '  throw Error("custom elements are off in this build");\n',
    1,
  ],
  // The prop's name, skipped by React: now an attribute without a meaning.
  ['    case "innerHTML":\n', '', 2],
  // What React puts instead of a script URL is itself one.
  [/"javascript:throw new Error\((?:[^"\\]|\\.)*"/g, '"about:blank"', 2],
];
// An address that is only text of an error message.
const ERRORS = ['"https://react.dev/errors/"', '"react.dev/errors/"', 1];

function replaced(source, pieces) {
  for (const [from, to, times] of pieces) {
    const parts = source.split(from);
    if (parts.length - 1 !== times) {
      throw new Error(`react-dom has ${parts.length - 1}, not ${times}, of: ${from}`);
    }
    source = parts.join(to);
  }
  return source;
}

const reactDom = {
  name: 'react-dom without HTML strings',
  setup(b) {
    const seen = [];
    b.onLoad({filter: /react-dom(-client)?\.production\.js$/}, ({path}) => {
      const client = path.endsWith('react-dom-client.production.js');
      seen.push(client);
      const pieces = client ? [...HTML_SINKS, ERRORS] : [ERRORS];
      return {contents: replaced(readFileSync(path, 'utf8'), pieces), loader: 'js'};
    });
    b.onEnd(() => {
      if (seen.filter(Boolean).length !== 1) throw new Error('react-dom-client was not read once');
    });
  },
};

const fromVendor = {
  name: 'packages from ui_vendor.js',
  setup(b) {
    b.onResolve({filter: VENDORED}, () => ({path: './ui_vendor.js', external: true}));
  },
};

const shared = {
  absWorkingDir: HERE,
  bundle: true,
  charset: 'utf8',
  define: {'process.env.NODE_ENV': '"production"'},
  format: 'esm',
  jsx: 'automatic',
  legalComments: 'none',
  logLevel: 'error',
  metafile: true,
  outdir: OUT,
  target: ['chrome150'],
  write: false,
};

const text = (result) => result.outputFiles[0].text;

// The packages with code in a build's output, by their directory in node_modules.
function packagesOf(...metas) {
  const dirs = new Set();
  for (const m of metas) {
    const [{inputs}] = Object.values(m.outputs);
    for (const [f, {bytesInOutput}] of Object.entries(inputs)) {
      if (!bytesInOutput) continue;
      const at = f.lastIndexOf('node_modules/');
      if (at < 0) continue;
      const name = f.slice(at + 'node_modules/'.length).split('/');
      dirs.add(join(HERE, f.slice(0, at), 'node_modules', ...name.slice(0, name[0].startsWith('@') ? 2 : 1)));
    }
  }
  return dirs;
}

function notices(dirs) {
  const all = new Map();
  for (const dir of dirs) {
    const p = JSON.parse(readFileSync(join(dir, 'package.json'), 'utf8'));
    const files = readdirSync(dir).filter((f) => /^(licen[cs]e|notice|copying)/i.test(f)).sort();
    if (!files.some((f) => /^(licen[cs]e|copying)/i.test(f))) throw new Error(`${p.name} has no license file`);
    all.set(
      `${p.name} ${p.version} (${p.license})`,
      files.map((f) => readFileSync(join(dir, f), 'utf8').trim()).join('\n\n'),
    );
  }
  // The rules of @develma/ui's styles are written by Tailwind CSS, which is not installed here.
  const mit = [...all.values()].find((t) => t.startsWith('MIT License') && t.includes('Permission is hereby'));
  all.set(
    'tailwindcss 4.3.5, in the styles of @develma/ui (MIT)',
    `MIT License\n\nCopyright (c) Tailwind Labs, Inc.\n\n${mit.slice(mit.indexOf('Permission is hereby')).split('SOFTWARE.')[0]}SOFTWARE.`,
  );
  const line = '='.repeat(80);
  return (
    'Third-party software in ui_vendor.js and pilot.css. Written by browser/webui/build.mjs.\n\n' +
    [...all].sort().map(([k, v]) => `${line}\n${k}\n${line}\n\n${v}\n`).join('\n')
  );
}

function changed(html, pieces) {
  for (const [from, to] of pieces) {
    if (html.split(from).length !== 2) throw new Error(`the page has no single ${from}`);
    html = html.replace(from, () => to);
  }
  return html;
}

function page() {
  const html = readFileSync(join(RESOURCES, 'index.html'), 'utf8');
  return changed(html, [
    ['<html lang="ko">', '<html lang="ko" data-ui-density="regular" data-ui-theme="system">'],
    // Its <style> would be refused by the CSP; the same rule is in the styles (its README).
    ['<title>', '<meta id="react-aria-pressable-style">\n<title>'],
    ['<link rel="stylesheet" href="/app.css">', '<link rel="stylesheet" href="/pilot.css">'],
    ['<body>', '<body class="ui-root">'],
    // The shell is src/shell.tsx's: these are its places.
    [
      html.slice(html.indexOf('<header id="top">'), html.indexOf('<script type="module"')),
      '<div id="shell"></div>\n<div class="pilot-layout">\n  <div id="side"></div>\n  <div class="pilot-content">\n' +
        '    <div id="said"></div>\n    <main id="app"></main>\n  </div>\n</div>\n',
    ],
  ]);
}

const replayPage = () =>
  changed(readFileSync(REPLAY, 'utf8'), [
    ['<html lang="ko">', '<html lang="ko" data-ui-density="regular" data-ui-theme="system">'],
    ['<title>', '<meta id="react-aria-pressable-style">\n<title>'],
    ['<link rel="stylesheet" href="app.css">', '<link rel="stylesheet" href="pilot.css">'],
    ['<body>\n<p id="error" hidden></p>', '<body class="ui-root">\n<div id="replay"></div>'],
    ['src="app.js"', 'src="replay.js"'],
  ]);

const HEAD = '// Built by browser/webui/build.mjs from browser/webui/src. Do not edit.\n';

async function build() {
  const vendor = await esbuild.build({
    ...shared,
    entryPoints: {ui_vendor: 'src/vendor.ts'},
    minify: true,
    plugins: [reactDom],
  });
  const pilot = await esbuild.build({
    ...shared,
    entryPoints: {pilot: 'src/pilot.tsx'},
    plugins: [fromVendor],
  });
  const replay = await esbuild.build({
    ...shared,
    entryPoints: {replay: 'src/replay_page.tsx'},
    plugins: [fromVendor],
  });
  const css = await esbuild.build({
    ...shared,
    entryPoints: {pilot: 'src/pilot.css'},
    external: ['./app.css'],
    minify: true,
  });
  // Every name the page's code takes from ui_vendor.js is there.
  const has = new Set(Object.values(vendor.metafile.outputs)[0].exports);
  for (const [, names] of (text(pilot) + text(replay)).matchAll(/import \{([^}]*)\} from "\.\/ui_vendor\.js"/g)) {
    for (const n of names.split(',').map((x) => x.trim().split(' as ')[0]).filter(Boolean)) {
      if (!has.has(n)) throw new Error(`src/vendor.ts does not export ${n}`);
    }
  }
  return {
    'NOTICES.txt': notices(packagesOf(vendor.metafile, css.metafile)),
    'index.html': page(),
    'pilot.css': text(css),
    'pilot.js': HEAD + text(pilot),
    'replay.html': replayPage(),
    'replay.js': HEAD + text(replay),
    'ui_vendor.js': HEAD + text(vendor),
  };
}

const sha = (bytes) => createHash('sha256').update(bytes).digest('hex');

function sources(out) {
  const src = readdirSync(join(HERE, 'src')).sort().map((f) => join('src', f));
  const files = ['build.mjs', 'package.json', 'pnpm-lock.yaml', 'pnpm-workspace.yaml', ...src, '../pegboard/webui/resources/index.html', relative(HERE, REPLAY)];
  return [
    ...files.map((f) => `${sha(readFileSync(join(HERE, f)))}  ${relative(join(HERE, '..'), join(HERE, f))}`),
    ...Object.entries(out).map(([f, t]) => `${sha(t)}  ${relative(join(HERE, '..'), join(OUT, f))}`),
  ].join('\n') + '\n';
}

const out = await build();
out.SOURCES = sources(out);
if (process.argv.includes('--check')) {
  const old = Object.keys(out).filter(
    (f) => !existsSync(join(OUT, f)) || readFileSync(join(OUT, f), 'utf8') !== out[f],
  );
  if (old.length) {
    console.error(`resources/react is not what src/ builds: ${old.join(', ')}. Run: pnpm build`);
    process.exit(1);
  }
  console.log('resources/react is what src/ builds');
} else {
  mkdirSync(OUT, {recursive: true});
  for (const [f, t] of Object.entries(out)) writeFileSync(join(OUT, f), t);
  console.log(Object.entries(out).map(([f, t]) => `${f} ${Buffer.byteLength(t)}`).join('\n'));
}
