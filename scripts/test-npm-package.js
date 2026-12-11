'use strict';

const assert = require('node:assert/strict');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const {spawnSync} = require('node:child_process');
const root = path.resolve(__dirname, '..');
const source = path.join(root, 'build/npm');
const pkg = require(path.join(source, 'package.json'));
const installer = require(path.join(source, 'install.js'));

function run(program, args, options = {}) {
  const result = spawnSync(program, args, {encoding: 'utf8', ...options});
  if (result.error) throw result.error;
  assert.equal(result.status, 0, `${program}: ${result.stderr}`);
  return result.stdout;
}

async function main() {
  assert.ok(process.env.npm_execpath, 'Run this with npm --prefix build/npm run test:package');
  const asset = installer.assetName();
  const releaseAsset = path.join(root, 'dist/artifacts', asset);
  const binary = process.env.SIGNOZ_TEST_BINARY || (fs.existsSync(releaseAsset) ? releaseAsset : path.join(root, 'target/release', process.platform === 'win32' ? 'signoz-cli.exe' : 'signoz-cli'));
  assert.equal(run(binary, ['--version']).trim(), pkg.version);
  const temporary = fs.mkdtempSync(path.join(os.tmpdir(), 'signoz-npm-pack-'));
  try {
    const env = {...process.env, npm_config_cache: path.join(temporary, 'cache')};
    const cliEnv = {...process.env, SIGNOZ_CONFIG: path.join(temporary, 'empty.toml')};
    delete cliEnv.SIGNOZ_URL;
    delete cliEnv.SIGNOZ_API_KEY;
    const npm = args => run(process.execPath, [process.env.npm_execpath, ...args], {cwd: source, env});
    const output = npm(['pack', '--ignore-scripts', '--json', '--pack-destination', temporary]);
    // npm 11 returns an array and npm 12 returns an object keyed by package name.
    const packages = Object.values(JSON.parse(output));
    assert.equal(packages.length, 1, 'Expected npm pack to produce one package');
    const [packed] = packages;
    assert.equal(packed.name, '@cognelis/signoz-cli');
    assert.equal(packed.version, pkg.version);
    const allow = new Set(['package.json', 'README.md', 'LICENSE', 'install.js', 'check-release.js', 'bin/signoz-cli.js']);
    assert.deepEqual(new Set(packed.files.map(file => file.path)), allow);
    const project = path.join(temporary, 'project');
    npm(['install', '--prefix', project, '--ignore-scripts', '--no-audit', '--no-fund', '--package-lock=false', path.join(temporary, packed.filename)]);
    const installed = path.join(project, 'node_modules/@cognelis/signoz-cli');
    assert.equal(JSON.parse(fs.readFileSync(path.join(installed, 'package.json'))).license, 'MIT');
    assert.deepEqual(fs.readFileSync(path.join(installed, 'LICENSE')), fs.readFileSync(path.join(root, 'LICENSE')));
    const launcher = path.join(installed, 'bin/signoz-cli.js');
    assert.ok(fs.existsSync(path.join(project, 'node_modules/.bin', process.platform === 'win32' ? 'signoz-cli.cmd' : 'signoz-cli')));
    const data = fs.readFileSync(binary);
    // The pre-release network fixture supplies the freshly built native binary.
    // Post-release verification repeats installation against the public URLs.
    await require(path.join(installed, 'install.js')).install({
      repository: 'https://github.com/example/signoz-cli',
      fetcher: async url => url.endsWith('/checksums.txt') ? Buffer.from(`${installer.sha256(data)} ${asset}\n`) : data,
    });
    const value = JSON.parse(run(process.execPath, [launcher, 'version', '--output', 'json'], {env: cliEnv}));
    assert.equal(value.data.version, pkg.version);
    assert.equal(value.schemaVersion, '1');
    cliEnv.CLAUDE_CONFIG_DIR = path.join(temporary, 'claude');
    assert.equal(run(process.execPath, [launcher, 'skill', 'show'], {env: cliEnv}),
      fs.readFileSync(path.join(root, 'plugins/signoz-cli/skills/signoz-cli/SKILL.md'), 'utf8'));
    const skills = JSON.parse(run(process.execPath, [launcher, 'skills', 'status', '--target', 'claude', '--output', 'json'], {env: cliEnv}));
    assert.equal(skills.command, 'skills.status');
    assert.ok(skills.data.length > 0);
    assert.ok(skills.data.every(item => item.agent === 'claude' && item.status === 'missing' && item.bundledVersion === pkg.version));
    assert.ok(!fs.existsSync(cliEnv.CLAUDE_CONFIG_DIR), 'status must not create an installation');
    const built = JSON.parse(run(process.execPath, [launcher, '--output', 'json', 'query', 'build', '--signal', 'logs', '--since', '1s', '--end', '@2000'], {env: cliEnv}));
    assert.equal(built.command, 'query.build');
    assert.equal(built.data.start, 1000);
    assert.equal(built.data.end, 2000);
    assert.equal(built.data.schemaVersion, 'v1');
    const queryFile = path.join(temporary, 'query.json');
    fs.writeFileSync(queryFile, JSON.stringify(built.data));
    const validated = JSON.parse(run(process.execPath, [launcher, '--raw', 'query', 'validate', '--file', queryFile, '--out', queryFile], {env: cliEnv}));
    assert.deepEqual(validated, built.data);
    assert.deepEqual(JSON.parse(fs.readFileSync(queryFile, 'utf8')), built.data);
    const aggregate = JSON.parse(run(process.execPath, [launcher, '--raw', 'query', 'build', '--signal', 'logs', '--aggregation', 'count', '--group-by', 'service.name', '--step', '60', '--start', '@1000', '--end', '@121000'], {env: cliEnv}));
    assert.equal(aggregate.requestType, 'time_series');
    assert.equal(aggregate.compositeQuery.queries[0].spec.aggregations[0].expression, 'count()');
    const retimed = JSON.parse(run(process.execPath, [launcher, '--raw', 'query', 'retime', '--file', queryFile, '--since', '1m', '--end', '@120000'], {env: cliEnv}));
    assert.equal(retimed.start, 60000);
    assert.equal(retimed.end, 120000);
    assert.deepEqual(retimed.compositeQuery, built.data.compositeQuery);
    const invalid = spawnSync(process.execPath, [launcher, '--output', 'json', 'logs', 'search', '--since', '0h'], {encoding: 'utf8', env: cliEnv});
    assert.equal(invalid.status, 2);
    assert.equal(invalid.stdout, '');
    assert.equal(JSON.parse(invalid.stderr).error.code, 'validation');
    assert.ok(run(process.execPath, [launcher, 'completion', 'zsh'], {env: cliEnv}).startsWith('#compdef signoz-cli\n'));
    console.log(`Packed ${packed.filename}; verified allowed files, native launch, JSON, Skill status, completion, and exit-code forwarding.`);
  } finally { fs.rmSync(temporary, {recursive: true, force: true}); }
}

main().catch(error => { console.error(error.message); process.exitCode = 1; });
