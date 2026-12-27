// Signs an unsigned device build with WeatherKit, which Exact writes no entitlement for, and its
// accessory extensions, each under a profile of its own.
//   bun run ios --sign-identity <identity> --profile <app.mobileprovision> --profile <extension.mobileprovision>...
//   bun sign-weather.mjs [--without-extensions] [--base-entitlements <plist>] <unsigned .ipa or .app> <signing identity> <new .ipa or .app> <.mobileprovision>...
// The profiles go in any order: each is matched by its app id. --without-extensions leaves the
// extensions out, and with them the forwarding of notifications.
// The identity is a name or SHA-1 `security find-identity -v -p codesigning` lists, or - for an
// ad hoc signature, which no iPhone installs.
import { spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, relative, resolve } from 'node:path';

const TEAM = 'com.apple.developer.team-identifier';
/** An entitlement to sign, and the capability that grants it, as the developer portal names it. */
const WEATHER = { key: 'com.apple.developer.weatherkit', capability: 'WeatherKit' };
/** What the system asks of an extension at each of these points. */
const POINTS = {
  'com.apple.accessory-data-provider': { key: 'com.apple.developer.accessory-data-provider', capability: 'Accessory Data Provider' },
  'com.apple.accessory-transport-security': { key: 'com.apple.developer.accessory-transport-security', capability: 'Accessory Transport Security' },
  'com.apple.accessory-transport-extension': { key: 'com.apple.developer.accessory-transport-extension', capability: 'Accessory Transport Extension' },
};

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

/** What a profile says. */
function readProfile(path) {
  const plist = run('security', ['cms', '-D', '-i', path]);
  const granted = read(plist, 'Entitlements') ?? fail(`${path} has no entitlements`);
  const prefix = read(plist, 'ApplicationIdentifierPrefix')?.[0], team = read(plist, 'TeamIdentifier')?.[0];
  if (!prefix || !team) fail(`${path} names no team`);
  const certificates = Array.from({ length: Number(text(plist, 'DeveloperCertificates')) }, (_, i) => text(plist, `DeveloperCertificates.${i}`));
  return { path, granted, appId: granted['application-identifier'], prefix, team, certificates, ios: !!read(plist, 'Platform')?.includes('iOS'), expires: Date.parse(text(plist, 'ExpirationDate')) };
}

/** The one profile for the app id `id`, refused unless it grants `needs` on iOS today. */
function profileFor(profiles, id, needs) {
  const found = profiles.filter((profile) => profile.appId === `${profile.prefix}.${id}`);
  if (found.length !== 1) fail(found.length ? `${found.length} profiles are for ${id}: give one` : `no profile given is for the app id ${id}`);
  const [profile] = found;
  if (profile.granted[needs.key] !== true) fail(`the profile for ${id} does not grant ${needs.key}: turn ${needs.capability} on for the app id, then make the profile again`);
  if (!profile.ios) fail(`the profile for ${id} is not for iOS`);
  if (profile.expires < Date.now()) fail(`the profile for ${id} has expired`);
  return profile;
}

/** The entitlements Exact derived, under the profile's team, and the one the bundle needs. */
function expand(value, id, prefix) {
  if (typeof value === 'string') return value
    .replaceAll('$(AppIdentifierPrefix)', `${prefix}.`)
    .replaceAll('$(TeamIdentifierPrefix)', `${prefix}.`)
    .replaceAll('$(CFBundleIdentifier)', id)
    .replace(/^SIMULATORX\./, `${prefix}.`);
  return Array.isArray(value) ? value.map((item) => expand(item, id, prefix)) : value;
}

function entitlementsFor(derived, id, { granted, appId, prefix, team }, needs) {
  const raw = { ...derived, 'application-identifier': appId, [TEAM]: team, 'get-task-allow': granted['get-task-allow'] === true, [needs.key]: true };
  const wanted = Object.fromEntries(Object.entries(raw).map(([key, value]) => [key, expand(value, id, prefix)]));
  // Push is development or production as the profile is.
  if (wanted['aps-environment'] && granted['aps-environment']) wanted['aps-environment'] = granted['aps-environment'];
  const refused = Object.keys(wanted).filter((key) => key !== 'get-task-allow' && !allows(granted[key], wanted[key]));
  if (refused.length) fail(`the profile for ${id} does not grant ${refused.join(', ')}`);
  return wanted;
}

function extensionBase(appWanted, appId, extensionId, needs) {
  const application = String(appWanted['application-identifier'] ?? '');
  const prefix = application.endsWith(appId) ? application.slice(0, -appId.length) : '';
  return {
    'application-identifier': `${prefix}${extensionId}`,
    ...(appWanted['com.apple.developer.team-identifier'] ? { 'com.apple.developer.team-identifier': appWanted['com.apple.developer.team-identifier'] } : {}),
    'get-task-allow': !!appWanted['get-task-allow'],
    ...(appWanted['com.apple.security.application-groups'] ? { 'com.apple.security.application-groups': appWanted['com.apple.security.application-groups'] } : {}),
    ...(appWanted['keychain-access-groups'] ? { 'keychain-access-groups': appWanted['keychain-access-groups'] } : {}),
    ...(appWanted['com.apple.developer.accessory-setup'] ? { 'com.apple.developer.accessory-setup': appWanted['com.apple.developer.accessory-setup'] } : {}),
    [needs.key]: true,
  };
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

/** Every path in `dir` whose name matches, the innermost first. */
const within = (dir, name) => readdirSync(dir).flatMap((entry) => {
  const path = join(dir, entry), stat = lstatSync(path);
  return [...stat.isDirectory() ? within(path, name) : [], ...name.test(entry) && !stat.isSymbolicLink() ? [path] : []];
});
const infoOf = (bundle) => json(readFileSync(join(bundle, 'Info.plist')));

const args = process.argv.slice(2), bare = args.includes('--without-extensions');
const baseAt = args.indexOf('--base-entitlements');
const baseEntitlementsPath = baseAt >= 0 ? args[baseAt + 1] : null;
const positional = args.filter((arg, i) => arg !== '--without-extensions' && !arg.startsWith('--')
  && (baseAt < 0 || i !== baseAt + 1));
const [input, identity, output, ...profilePaths] = positional;
if (baseAt >= 0 && (!baseEntitlementsPath || baseEntitlementsPath.startsWith('--'))) {
  console.error('--base-entitlements takes a plist path');
  process.exit(2);
}
if (!profilePaths.length || args.some((arg) => arg.startsWith('--') && arg !== '--without-extensions' && arg !== '--base-entitlements')) {
  console.error('usage: bun sign-weather.mjs [--without-extensions] [--base-entitlements <plist>] <unsigned .ipa or .app> <signing identity> <new .ipa or .app> <.mobileprovision>...');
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
  const app = join(payload, apps[0]);
  if (bare) rmSync(join(app, 'Extensions'), { recursive: true, force: true });

  // The extensions first: the app's signature seals theirs.
  const extensionBundles = within(app, /\.(appex|app|xpc)$/).map((path) => {
    const point = dirname(path) === join(app, 'Extensions') && path.endsWith('.appex') ? infoOf(path).EXAppExtensionAttributes?.EXExtensionPointIdentifier : undefined;
    return { path, needs: POINTS[point] ?? fail(`the app holds ${relative(app, path)}, which this script does not sign`) };
  });
  const profiles = profilePaths.map((path) => readProfile(resolve(path)));
  const appInfo = infoOf(app);
  const appId = appInfo.CFBundleIdentifier ?? fail(`${basename(app)} has no bundle id`);
  const appProfile = profileFor(profiles, appId, WEATHER);
  const appBase = baseEntitlementsPath ? json(readFileSync(resolve(baseEntitlementsPath))) : entitlementsOf(app);
  const appWanted = entitlementsFor(appBase, appId, appProfile, WEATHER);
  const bundles = extensionBundles.map((bundle) => {
    bundle.id = infoOf(bundle.path).CFBundleIdentifier ?? fail(`${basename(bundle.path)} has no bundle id`);
    bundle.profile = profileFor(profiles, bundle.id, bundle.needs);
    bundle.wanted = entitlementsFor(extensionBase(appWanted, appId, bundle.id, bundle.needs), bundle.id, bundle.profile, bundle.needs);
    return bundle;
  });
  bundles.push({ path: app, id: appId, needs: WEATHER, profile: appProfile, wanted: appWanted });
  if (new Set(bundles.map(({ profile }) => profile.team)).size > 1) fail('the profiles are of different teams');

  addPlistKeys(join(app, 'Info.plist'), JSON.parse(readFileSync(resolve(import.meta.dir, 'ios-plist.json'), 'utf8')));
  const sign = (path, ...options) => run('codesign', ['--force', '--sign', identity, '--timestamp=none', ...options, path]);
  for (const path of within(app, /\.(framework|dylib)$/)) sign(path);
  for (const { path, profile, wanted } of bundles) {
    copyFileSync(profile.path, join(path, 'embedded.mobileprovision'));
    const entitlements = join(scratch, 'entitlements.plist');
    writeFileSync(entitlements, run('plutil', ['-convert', 'xml1', '-o', '-', '-'], JSON.stringify(wanted)));
    sign(path, '--entitlements', entitlements);
  }

  run('codesign', ['--verify', '--deep', '--strict', app]);
  for (const { path, id, profile, wanted } of bundles) {
    if (!same(entitlementsOf(path), wanted)) fail(`the signature of ${id} does not hold the entitlements asked for`);
    if (identity === '-') continue;
    run('codesign', ['-d', `--extract-certificates=${join(scratch, 'certificate')}`, path]);
    if (!profile.certificates.includes(readFileSync(join(scratch, 'certificate0')).toString('base64'))) fail(`the profile for ${id} does not name the certificate that signed: choose another identity, or add it to the profile`);
  }
  if (out.endsWith('.app')) cpSync(app, out, { recursive: true, verbatimSymlinks: true });
  else {
    const zip = spawnSync('zip', ['-qry', out, 'Payload'], { cwd: scratch });
    if (zip.status !== 0) fail(`zip failed: ${zip.error?.message ?? zip.stderr}`);
  }
  for (const { id, wanted } of bundles) console.log(`sign-weather: signed ${id}${identity === '-' ? ' ad hoc' : ''} with ${Object.keys(wanted).sort().join(', ')}`);
  console.log(out);
} catch (error) {
  console.error(error.message);
  process.exitCode = 1;
} finally {
  rmSync(scratch, { recursive: true });
}
