import { cpSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';
import { execFileSync } from 'node:child_process';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const dist = path.join(root, 'dist');
const chromeDir = path.join(dist, 'chrome');
const firefoxDir = path.join(dist, 'firefox');
const makeZip = process.argv.includes('--zip');

rmSync(dist, { recursive: true, force: true });
mkdirSync(chromeDir, { recursive: true });
mkdirSync(firefoxDir, { recursive: true });

await build({
  entryPoints: [
    path.join(root, 'src', 'background.ts'),
    path.join(root, 'src', 'popup.ts'),
    path.join(root, 'src', 'options.ts'),
  ],
  outdir: chromeDir,
  bundle: true,
  format: 'esm',
  target: ['chrome120', 'firefox121'],
  sourcemap: false,
  logLevel: 'info',
});

for (const file of ['popup.html', 'options.html', 'popup.css']) {
  cpSync(path.join(root, 'src', file), path.join(chromeDir, file));
}
cpSync(path.join(root, 'icons'), path.join(chromeDir, 'icons'), { recursive: true });

const baseManifest = JSON.parse(readFileSync(path.join(root, 'manifest.json'), 'utf8'));
writeFileSync(path.join(chromeDir, 'manifest.json'), JSON.stringify(baseManifest, null, 2) + '\n');

cpSync(chromeDir, firefoxDir, { recursive: true });
const ffPatch = JSON.parse(readFileSync(path.join(root, 'manifest.firefox.json'), 'utf8'));
const ffManifest = { ...baseManifest, ...ffPatch };
writeFileSync(path.join(firefoxDir, 'manifest.json'), JSON.stringify(ffManifest, null, 2) + '\n');

if (makeZip) {
  const py = process.platform === 'win32' ? 'python' : 'python3';
  const zipScript = [
    'import pathlib, sys, zipfile',
    'src = pathlib.Path(sys.argv[1])',
    'out = pathlib.Path(sys.argv[2])',
    'with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:',
    '    for p in sorted(src.rglob("*")):',
    '        if p.is_file():',
    '            z.write(p, p.relative_to(src).as_posix())',
  ].join('\n');
  execFileSync(py, ['-c', zipScript, chromeDir, path.join(dist, 'TimeWillBill-extension-chrome.zip')]);
  execFileSync(py, ['-c', zipScript, firefoxDir, path.join(dist, 'TimeWillBill-extension-firefox.zip')]);
}

console.log('Built extension bundles in dist/chrome and dist/firefox.');
