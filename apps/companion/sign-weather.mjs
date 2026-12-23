// Signs an unsigned device build with WeatherKit, which Exact writes no entitlement for.
//   bun exact.mjs ios --device --archive tornante.ipa --unsigned --development
//   bun sign-weather.mjs <unsigned .ipa or .app> <.mobileprovision> <signing identity> <new .ipa or .app>
// The identity is a name or SHA-1 `security find-identity -v -p codesigning` lists, or - for an
// ad hoc signature, which no iPhone installs.
import { spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, join, resolve } from 'node:path';

const WEATHER = 'com.apple.developer.weatherkit', TEAM = 'com.apple.developer.team-identifier';

const fail = (why) => { throw new Error(`sign-weather: ${why}`); };
const attempt = (cmd, args, input) => spawnSync(cmd, args, { input, maxBuffer: 1 << 28 });
const run = (cmd, args, input) => {
  const r = attempt(cmd, args, input);
  if (r.status !== 0) fail(`${cmd} ${args[0]} failed: ${r.error?.message ?? r.stderr.toString().trim()}`);
  return r.stdout;
};
/** The array or dictionary at `key` of the plist `data`, or undefined. */
const read = (data, key) => {
  const r = attempt('plutil', ['-extract', key.replaceAll('.', '\\.'), 'json', '-o', '-', '-'], data);
  return r.status === 0 ? JSON.parse(r.stdout) : undefined;
};
const text = (data, path) => run('plutil', ['-extract', path, 'raw', '-o', '-', '-'], data).toString().trim();
const json = (data) => JSON.parse(run('plutil', ['-convert', 'json', '-o', '-', '-'], data));
const same = (a, b) => Bun.deepEquals(a, b, true);
const entitlementsOf = (app) => json(run('codesign', ['-d', '--entitlements', '-', '--xml', app]));

/** Whether a profile's value for an entitlement allows the one to sign: itself, `*`, or a `prefix.*`. */
const allows = (granted, wanted) => {
  if (Array.isArray(wanted)) return wanted.every((one) => allows(granted, one));
  if (Array.isArray(granted)) return granted.some((one) => allows(one, wanted));
  if (typeof granted === 'string' && granted.endsWith('*')) return typeof wanted === 'string' && wanted.startsWith(granted.slice(0, -1));
  return same(granted, wanted);
};

/** What the profile says, refused unless it grants WeatherKit to `bundleId` on iOS today. */
function readProfile(path, bundleId) {
  const plist = run('security', ['cms', '-D', '-i', path]);
  const granted = read(plist, 'Entitlements') ?? fail('the profile has no entitlements');
  const appId = granted['application-identifier'], prefix = read(plist, 'ApplicationIdentifierPrefix')?.[0], team = read(plist, 'TeamIdentifier')?.[0];
  if (!prefix || !team) fail('the profile names no team');
  if (appId !== `${prefix}.${bundleId}`) fail(`the profile is for another app id, not ${bundleId}`);
  if (granted[WEATHER] !== true) fail(`the profile does not grant ${WEATHER}: turn WeatherKit on for the app id, then make the profile again`);
  if (!read(plist, 'Platform')?.includes('iOS')) fail('the profile is not for iOS');
  if (Date.parse(text(plist, 'ExpirationDate')) < Date.now()) fail('the profile has expired');
  const certificates = Array.from({ length: Number(text(plist, 'DeveloperCertificates')) }, (_, i) => text(plist, `DeveloperCertificates.${i}`));
  return { granted, appId, prefix, team, certificates };
}

/** The entitlements Exact derived, under the profile's team, and WeatherKit. */
function entitlementsFor(derived, { granted, appId, prefix, team }) {
  const wanted = { ...derived, 'application-identifier': appId, [TEAM]: team, 'get-task-allow': granted['get-task-allow'] === true, [WEATHER]: true };
  // Exact has no team to name in an unsigned build: a placeholder stands in the Keychain groups.
  if (wanted['keychain-access-groups']) wanted['keychain-access-groups'] = wanted['keychain-access-groups'].map((group) => group.replace(/^SIMULATORX\./, `${prefix}.`));
  // Push is development or production as the profile is.
  if (wanted['aps-environment'] && granted['aps-environment']) wanted['aps-environment'] = granted['aps-environment'];
  const refused = Object.keys(wanted).filter((key) => key !== 'get-task-allow' && !allows(granted[key], wanted[key]));
  if (refused.length) fail(`the profile does not grant ${refused.join(', ')}`);
  return wanted;
}

/** Apple keys Exact does not write, as dev-client.mjs adds them. */
function addPlistKeys(path, keys) {
  const written = json(readFileSync(path));
  for (const [key, value] of Object.entries(keys)) {
    const present = written[key];
    if (present === undefined) run('plutil', ['-insert', key, '-json', JSON.stringify(value), path]);
    else if (!same(present, value)) fail(`Exact wrote ${key} itself; drop it from ios-plist.json`);
  }
}

/** Every framework and library in `dir`, the innermost first. */
const nested = (dir) => readdirSync(dir).flatMap((name) => {
  const path = join(dir, name), stat = lstatSync(path), code = /\.(framework|dylib)$/.test(name) && !stat.isSymbolicLink();
  return [...stat.isDirectory() ? nested(path) : [], ...code ? [path] : []];
});

const [input, profilePath, identity, output, ...rest] = process.argv.slice(2);
if (!output || rest.length) {
  console.error('usage: bun sign-weather.mjs <unsigned .ipa or .app> <.mobileprovision> <signing identity> <new .ipa or .app>');
  process.exit(2);
}
const scratch = mkdtempSync(join(tmpdir(), 'tornante-sign-'));
try {
  const out = resolve(output);
  if (!/\.(ipa|app)$/.test(out)) fail('the output is an .ipa or an .app');
  if (existsSync(out)) fail(`${out} exists already`);
  const payload = join(scratch, 'Payload');
  if (input.endsWith('.ipa')) run('unzip', ['-q', resolve(input), '-d', scratch]);
  else {
    mkdirSync(payload);
    cpSync(resolve(input), join(payload, basename(resolve(input))), { recursive: true, verbatimSymlinks: true });
  }
  const apps = readdirSync(payload).filter((name) => name.endsWith('.app'));
  if (apps.length !== 1) fail(`expected one app in ${input}, found ${apps.length}`);
  const app = join(payload, apps[0]), info = join(app, 'Info.plist');
  // Each of these is an app id of its own, with its own profile.
  for (const kind of ['PlugIns', 'Extensions', 'Watch', 'AppClips']) if (existsSync(join(app, kind))) fail(`the app holds ${kind}, which need profiles of their own`);

  const bundleId = json(readFileSync(info)).CFBundleIdentifier ?? fail('the app has no bundle id');
  const profile = readProfile(resolve(profilePath), bundleId), wanted = entitlementsFor(entitlementsOf(app), profile);
  addPlistKeys(info, JSON.parse(readFileSync(resolve(import.meta.dir, 'ios-plist.json'), 'utf8')));
  copyFileSync(resolve(profilePath), join(app, 'embedded.mobileprovision'));

  const entitlements = join(scratch, 'entitlements.plist');
  writeFileSync(entitlements, run('plutil', ['-convert', 'xml1', '-o', '-', '-'], JSON.stringify(wanted)));
  const sign = (path, ...args) => run('codesign', ['--force', '--sign', identity, '--timestamp=none', ...args, path]);
  for (const path of nested(app)) sign(path);
  sign(app, '--entitlements', entitlements);

  run('codesign', ['--verify', '--deep', '--strict', app]);
  if (!same(entitlementsOf(app), wanted)) fail('the signature does not hold the entitlements asked for');
  if (identity !== '-') {
    run('codesign', ['-d', `--extract-certificates=${join(scratch, 'certificate')}`, app]);
    if (!profile.certificates.includes(readFileSync(join(scratch, 'certificate0')).toString('base64'))) fail('the profile does not name the certificate that signed: choose another identity, or add it to the profile');
  }
  if (out.endsWith('.app')) cpSync(app, out, { recursive: true, verbatimSymlinks: true });
  else {
    const zip = spawnSync('zip', ['-qry', out, 'Payload'], { cwd: scratch });
    if (zip.status !== 0) fail(`zip failed: ${zip.error?.message ?? zip.stderr}`);
  }
  console.log(`sign-weather: signed ${bundleId}${identity === '-' ? ' ad hoc' : ''} with ${Object.keys(wanted).sort().join(', ')}\n${out}`);
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  rmSync(scratch, { recursive: true });
}
