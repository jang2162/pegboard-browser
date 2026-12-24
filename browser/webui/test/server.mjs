// Serves the page's resources as chrome://pegboard does (pegboard_ui.cc): by base name, with
// index.html for any other path and the same CSP, from the lists of the GN file. Only
// chrome://resources/js/cr.js is not there: test/daemon.js takes its place, as /cr.js.
//
//   node test/server.mjs off|on <port> [<another repository root for the resources>]
import {createServer} from 'node:http';
import {readFileSync} from 'node:fs';
import {basename, dirname, join} from 'node:path';
import {fileURLToPath, pathToFileURL} from 'node:url';

const HERE = dirname(fileURLToPath(import.meta.url));

/** The resources a build of `mode` embeds: base name -> file, read out of BUILD.gn. */
export function resources(mode, root = join(HERE, '../../..')) {
  const webui = join(root, 'browser/pegboard/webui');
  const gn = readFileSync(join(webui, 'BUILD.gn'), 'utf8');
  const action = gn.slice(gn.indexOf('action("resources")'), gn.indexOf('outputs = ['));
  const names = (text) => [...text.matchAll(/"([^"]+\.(?:js|css|html|svg))"/g)].map((m) => m[1]);
  const [always, choice] = action.split('if (pegboard_react_ui) {');
  const list = names(always);
  if (choice) {
    const [on, off] = choice.split('} else {');
    list.push(...names(mode === 'on' ? on : off));
  }
  return new Map(
    list.map((f) => [
      basename(f),
      f.startsWith('//pegboard/branding/') ? join(root, 'browser/branding', f.slice(20)) : join(webui, f),
    ]),
  );
}

/** pegboard_ui.cc's kCsp, without chrome://resources (nothing comes from there here). */
export function csp(root = join(HERE, '../../..')) {
  const cc = readFileSync(join(root, 'browser/pegboard/webui/pegboard_ui.cc'), 'utf8');
  const table = cc.slice(cc.indexOf('kCsp[] = {'), cc.indexOf('};', cc.indexOf('kCsp[] = {')));
  const all = [...table.matchAll(/"([^"]+;)"/g)].map((m) => m[1]);
  if (all.length !== 17) throw new Error(`read ${all.length} CSP directives`);
  return all.join(' ').replace(' chrome://resources', '');
}

const TYPES = {js: 'text/javascript', css: 'text/css', svg: 'image/svg+xml', html: 'text/html'};

export function serve(mode, port, root) {
  const files = resources(mode, root);
  const policy = csp(root);
  const server = createServer((req, res) => {
    const name = new URL(req.url, 'http://x').pathname.slice(1);
    let body;
    let type = name.split('.').pop();
    if (name === 'cr.js') body = readFileSync(join(HERE, 'daemon.js'));
    else if (name === 'fixtures.js') body = readFileSync(join(HERE, 'fixtures.js'));
    // An image of the live screen or of a recording (chrome://pegboard/live/…, /frame/…).
    else if (/^(live|frame)\//.test(name)) {
      body = `<svg xmlns="http://www.w3.org/2000/svg" width="800" height="500"><rect width="800" height="500" fill="#ddd"/><text x="40" y="80" font-size="32">${name.split('/')[0]}</text></svg>`;
      type = 'svg';
    } else if (files.has(name)) body = readFileSync(files.get(name));
    else {
      body = readFileSync(files.get('index.html'));
      type = 'html';
    }
    if (type === 'js') body = body.toString().replaceAll('chrome://resources/js/cr.js', '/cr.js');
    res.writeHead(200, {
      'Content-Type': `${TYPES[type]}; charset=utf-8`,
      'Content-Security-Policy': policy,
      'Cache-Control': 'no-store',
    });
    // The page asks for the live screen's next image at once: it stands still after three.
    const n = name.startsWith('live/') ? Number(name.split('/')[2]) : 0;
    setTimeout(() => res.end(body), n > 3 ? 20000 : n ? 60 : 0);
  });
  return new Promise((ok) => server.listen(port, '127.0.0.1', () => ok(server)));
}

if (import.meta.url === pathToFileURL(process.argv[1] || '').href) {
  const [mode, port, root] = process.argv.slice(2);
  await serve(mode, Number(port), root);
  console.log(`${mode} on http://127.0.0.1:${port}`);
}
