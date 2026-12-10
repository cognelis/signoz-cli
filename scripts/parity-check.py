#!/usr/bin/env python3
"""Replay the five-CLI audit against local builds or a directory of installed binaries."""
import argparse
import csv
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

ROOT = Path(__file__).resolve().parents[1]
BASELINE = ROOT / 'scripts/fixtures/cli-parity-cases.tsv'
CLIS = ('signoz-cli', 'mongodb-cli', 'langfuse-cli', 'jira-cli', 'redys-cli')
INVALID = set('init_no_tty bad badop badop_table badlang dupflag extra dry_local bad_agent comp_bogus duplicate underscore long bogus_config extra_config out_empty help_bogus profile_version init_pos failure_preserves'.split())
CONFIG_ERROR = set('auth0 show_default broken_config default_key raw_unknown doctor_skip'.split())
PROFILE_LIST = {'group', 'profiles0', 'pref', 'suff', 'post_add', 'profiles', 'after_remove'}
VERSION = {'version', 'version_raw', 'as_raw', 'json_flag', 'raw_table', 'json_eq', 'raw_json', 'broken_version', 'version_file'}
CONFIG_SHOW = {'cfg', 'local_after', 'current_lang', 'cfg_file', 'existing_config'}
PLANS = {'preview', 'preview_file', 'preview_raw_file', 'broken_preview', 'existing_preview', 'nested_preview'}
RAW = {'version_raw', 'as_raw', 'raw_table', 'pref', 'suff', 'preview_raw_file', 'raw_json'}
MARKDOWN = {'skill', 'skill_json', 'skill_raw', 'skill_file', 'broken_skill'}
HELP = {'none', 'help_verb', 'help_post', 'config_help'}
SKILLS = {'skill_status': 'missing', 'skill_inst': 'installed', 'status_after': 'current', 'broken_status': 'current',
          'skill_repeat': 'installed', 'skill_repeat2': 'unchanged', 'stale': 'different'}
SHELL = {'comp_' + s: s for s in ['zsh', 'fish', 'bash', 'powershell', 'elvish']}
SHELL.update(comp_file='zsh', broken_comp='zsh')
PREVIOUS = 'previous-content\n'


def check(ok, message):
    if not ok:
        raise ValueError(message)


def executable(cli, directory, debug):
    if directory:
        return directory.resolve() / cli
    repo = ROOT.parent / ('redis-cli' if cli == 'redys-cli' else cli)
    if cli in ('mongodb-cli', 'signoz-cli'):
        return repo / 'target' / ('debug' if debug else 'release') / cli
    return repo / 'bin' / (cli + ('.js' if cli == 'redys-cli' else '.mjs'))


def environment(home):
    # No user profiles, real keychains, tokens or cloud endpoints are inherited.
    node = subprocess.check_output([shutil.which('node') or 'node', '-p', 'process.execPath'], text=True).strip()
    return {
        'PATH': str(Path(node).parent) + os.pathsep + os.environ['PATH'], 'HOME': str(home), 'USERPROFILE': str(home), 'LANG': 'en_US.UTF-8',
        'TMPDIR': str(home), 'XDG_CONFIG_HOME': str(home / 'xdg'), 'APPDATA': str(home / 'appdata'),
        'CODEX_HOME': str(home / 'codex'), 'CLAUDE_CONFIG_DIR': str(home / 'claude'),
        'REDIS_CLI_CONFIG_DIR': str(home / 'redis'), 'JIRA_CONFIG': str(home / 'jira.json'),
        'SIGNOZ_CONFIG': str(home / 'sig.toml'), 'MONGODB_CLI_CONFIG': str(home / 'mongo.toml'),
        'SIGNOZ_CLI_CREDENTIAL_STORE': 'file', 'MONGODB_CLI_CREDENTIAL_STORE': 'file',
        'LANGFUSE_CREDENTIAL_STORE': 'file', 'REDIS_CLI_CREDENTIAL_STORE': 'file',
    }


def check_result(case, cli, proc, exported, saved, config_path):
    rc, out, err = proc.returncode, proc.stdout, proc.stderr
    expected = 2 if case in INVALID else 3 if case in CONFIG_ERROR else 0
    check(rc == expected, f'expected exit {expected}, got {rc}')
    if rc:
        if case == 'doctor_skip':
            report = json.loads(out)
            check(report.get('command') == 'doctor' and report.get('schemaVersion') == '1', 'expected doctor report on stdout')
            data = report['data']
            checks = data.get('checks') if isinstance(data, dict) else data
            check(isinstance(checks, list) and checks, 'missing diagnostic checks')
        else:
            check(not out, 'unexpected stdout on failure')
            if case != 'badop_table':
                envelope = json.loads(err)
                check(envelope.get('schemaVersion') == '1', 'expected versioned error')
                error = envelope['error']
                check(bool(error['code'] and error['message']), 'missing structured error')
            else:
                check(bool(err.strip()) and not err.lstrip().startswith('{'), 'expected human-readable error')
        if exported:
            check(saved == (PREVIOUS if case == 'failure_preserves' else None), 'failed export modified file')
        return

    if exported:
        check(not out, 'expected silent export')
        check(saved is not None and saved != PREVIOUS, 'successful command did not replace file')
    content = saved if exported else out
    if case in HELP:
        check('cli' in content.lower() or 'profile' in content.lower() or 'config' in content.lower(), 'expected topic help')
        return
    if case in MARKDOWN:
        check(content.startswith('---\n') and 'name:' in content and '## ' in content, 'expected native Skill Markdown')
        return
    if case in SHELL:
        check(cli in content and len(content.splitlines()) > 1, 'missing completion script')
        if SHELL[case] == 'zsh':
            check(content.startswith('#compdef'), 'missing zsh header')
            syntax = subprocess.run(['zsh', '-n'], input=content, capture_output=True, text=True)
            check(syntax.returncode == 0, 'invalid zsh script')
        return
    if case in {'version_flag', 'V', 'v'}:
        check(re.fullmatch(r'\d+\.\d+\.\d+[^\s]*', content.strip()), 'expected bare version')
        return
    if case in {'table', 'list_table', 'format'}:
        check(bool(content.strip()), 'empty human-readable output')
        if case != 'format':
            check('beta' in content and 'alpha' in content and '[Object]' not in content, 'table omitted profile details')
        return

    value = json.loads(content)
    if case in RAW:
        data = value
        check('schemaVersion' not in value or case in VERSION and 'version' in value, 'expected raw payload')
    else:
        check(isinstance(value, dict) and value.get('schemaVersion') == '1', 'expected string schemaVersion 1')
        check(value.get('command') and ' ' not in value['command'], 'expected dot-separated command ID')
        check(isinstance(value.get('meta'), dict) and 'data' in value, 'expected data and meta')
        data = value['data']

    if case in VERSION:
        check(isinstance(data.get('version'), str), 'missing version')
    elif case in PROFILE_LIST:
        current = 'beta' if case == 'profiles' else None
        names = ['alpha', 'beta'] if case == 'profiles' else ['alpha'] if case in {'post_add', 'after_remove'} else []
        check('current' in data and data['current'] == current, f'expected current={current}')
        check(sorted(p['name'] for p in data['profiles']) == names, 'incorrect profile list')
    elif case in CONFIG_SHOW:
        check('current' in data and isinstance(data.get('profiles'), list), 'expected current and profiles array')
        check(data.get('language') == ('zh' if case == 'current_lang' else 'en'), 'incorrect completion language')
    elif case in PLANS:
        check(data.get('executed') is False, 'missing offline execution marker')
        fields = {'signoz-cli': 'requests', 'mongodb-cli': 'request', 'jira-cli': 'path', 'langfuse-cli': 'method', 'redys-cli': 'request'}
        check(fields[cli] in data, 'missing product request')
    elif case in SKILLS:
        check(isinstance(data, list) and data, 'missing Skill results')
        check(all(s.get('status') == SKILLS[case] and s.get('agent') == 'codex' and s.get('path') for s in data),
              'incorrect Skill status, target or path')
        for skill in data:
            directory = Path(skill['path'])
            check(directory.is_absolute() and directory.name != 'SKILL.md', 'expected a Skill directory')
            if case != 'skill_status':
                check((directory / 'SKILL.md').is_file(), 'installed Skill missing')
            if case == 'stale':
                check('SKILL.md' in skill['changedFiles'], 'modified file missing from Skill status')
    elif case in {'path', 'broken_path'}:
        check(Path(data['path']).resolve() == config_path, 'incorrect config path')
    elif case in {'en', 'zh'}:
        check(data.get('key') == 'language' and data.get('value') == case, 'unexpected settings receipt')
    elif case == 'status_selected':
        check(data.get('verified') is False and data.get('profile') == 'beta', 'incorrect local auth status')
    elif case == 'show_selected':
        check(data.get('name', data.get('profile')) == 'beta', 'wrong selected profile')
    elif case in {'add', 'add2', 'dot'}:
        check(data.get('name') == {'add': 'alpha', 'add2': 'beta', 'dot': 'qa.eu'}[case], 'wrong added profile')
    elif case == 'use':
        check(data.get('current') == 'beta', 'missing active profile in receipt')
    elif case == 'remove':
        check(data.get('name') == 'beta' and data.get('removed') is True, 'incorrect removal receipt')
    else:
        raise ValueError(f'no acceptance check for {case}')


def run_cli(cli, rows, args):
    binary = executable(cli, args.bin_dir, args.debug)
    check(binary.is_file(), f'{binary} missing')
    results = []
    with tempfile.TemporaryDirectory(prefix='cli-parity-') as tmp:
        for group in ('基础', '补充', '文件'):
            home = Path(tmp) / group
            home.mkdir()
            env = environment(home)
            config_path = None
            group_rows = [row for row in rows if row['组别'] == group and row['CLI'] == cli]
            # The original audit installed the Skill before modifying its on-disk copy.
            for row in sorted(group_rows, key=lambda r: r['场景'] == 'stale'):
                case = row['场景']
                words = shlex.split(row['参数'])
                output = None
                if '--out-file' in words and words[words.index('--out-file') + 1]:
                    output = home / words[words.index('--out-file') + 1]
                    if output.name == 'old':
                        output.write_text(PREVIOUS)
                    elif output.exists():
                        output.unlink()
                if case == 'broken_path':
                    check(config_path is not None and home.resolve() in config_path.parents, 'refusing to corrupt non-fixture config')
                    config_path.parent.mkdir(exist_ok=True, parents=True)
                    config_path.write_text('!bad config [')
                if case == 'stale':
                    check(any((home / '.agents/skills').glob('*/SKILL.md')), 'no installed test Skills')
                    for skill in (home / '.agents/skills').glob('*/SKILL.md'):
                        skill.write_text('old\n')
                proc = subprocess.run([str(binary), *words], cwd=home, env=env, stdin=subprocess.DEVNULL,
                                      text=True, capture_output=True, timeout=25)
                saved = output.read_text() if output and output.is_file() else None
                reason = ''
                try:
                    if case == 'path':
                        config_path = Path(json.loads(proc.stdout)['data']['path']).resolve()
                    check_result(case, cli, proc, output, saved, config_path)
                except (ValueError, KeyError, TypeError, AttributeError) as exc:
                    reason = str(exc)
                def brief(text):
                    return ' '.join((text or '').replace(str(home.resolve()), '<TEMP>').replace(str(home), '<TEMP>').split())[:220]
                results.append([cli, group, case, row['参数'], proc.returncode, 'FAIL' if reason else 'PASS',
                                reason, brief(proc.stdout), brief(proc.stderr), brief(saved)])
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin-dir', type=Path, help='directory containing all five executables')
    parser.add_argument('--debug', action='store_true', help='use local Rust debug builds')
    parser.add_argument('--cli', choices=CLIS, action='append', help='run a subset during development')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    with BASELINE.open() as handle:
        rows = list(csv.DictReader(handle, delimiter='\t'))
    check(len(rows) == 465 and len({(r['CLI'], r['组别'], r['场景']) for r in rows}) == 465, 'audit inventory changed')
    tools = args.cli or CLIS
    with ThreadPoolExecutor(max_workers=len(tools)) as pool:
        results = [item for part in pool.map(lambda cli: run_cli(cli, rows, args), tools) for item in part]
    check(len(results) == 93 * len(tools), 'incomplete run')
    with args.output.open('w', newline='') as handle:
        w = csv.writer(handle, delimiter='\t', lineterminator='\n')
        w.writerow(['CLI', '组别', '场景', '参数', '退出码', '结果', '差异', 'stdout 摘要', 'stderr 摘要', '文件摘要'])
        w.writerows(results)
    failed = [r for r in results if r[5] == 'FAIL']
    for row in failed:
        print(row[0], row[2], row[6])
    print(f'{len(results)-len(failed)}/{len(results)} passed')
    return int(bool(failed))


if __name__ == '__main__':
    raise SystemExit(main())
