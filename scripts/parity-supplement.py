#!/usr/bin/env python3
"""Check the public zsh vocabulary, Skill repair, and credential-store selection across the five packages."""
import argparse
import csv
import json
import os
from pathlib import Path
import re
import runpy
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor

BASE = Path(__file__).resolve().parent
suite = runpy.run_path(str(BASE / 'parity-check.py'))
with (BASE / 'fixtures/cli-common-completion.tsv').open() as source:
    TERMS = list(csv.DictReader(source, delimiter='\t'))
PREVIEW = {'signoz-cli':'metrics list', 'mongodb-cli':'documents find', 'jira-cli':'issue get',
           'redys-cli':'keys scan', 'langfuse-cli':'api prompts list'}
QUERIES = {'root':'', 'profile':'profile ', 'auth':'auth ', 'config':'config ', 'skills':'skills ',
           'config.set':'config set ', 'language':'config set language ', 'credential-store':'config set credential-store ',
           'output':'--output ', 'target':'skills install --target ', 'global':'--', 'migration':'config set credential-store keychain --',
           'skill-flags':'skills install --', 'login-flags':'auth login --', 'doctor-flags':'doctor --'}
ANSI = re.compile(r'\x1b\[[0-?]*[ -/]*[@-~]')


def run_one(cli, args):
    binary = suite['executable'](cli, args.bin_dir, False).resolve()
    checks = []
    with tempfile.TemporaryDirectory(prefix='cli-supplement-') as folder:
        home = Path(folder).resolve()
        env = suite['environment'](home)
        commands = home / 'bin'
        commands.mkdir()
        (commands / cli).symlink_to(binary)
        env.update(PATH=str(commands) + os.pathsep + env['PATH'], TERM='dumb', PARITY_MENU_DIR=str(home))
        def invoke(*words, rc=0):
            p = subprocess.run([str(binary), *words], env=env, cwd=home, stdin=subprocess.DEVNULL,
                               capture_output=True, text=True, timeout=20)
            if p.returncode != rc:
                raise ValueError(f'{cli} {words}: exit {p.returncode}, {p.stderr[:150]}')
            return p.stdout
        def record(kind, item, passed):
            checks.append((cli, kind, item, 'PASS' if passed else 'FAIL'))

        for key in ['SIGNOZ_CLI_CREDENTIAL_STORE','MONGODB_CLI_CREDENTIAL_STORE','LANGFUSE_CREDENTIAL_STORE','REDIS_CLI_CREDENTIAL_STORE']:
            env.pop(key, None)
        # Empty fixture: no credential is opened or moved. Stateful migration is tested per product.
        for label,migration in [('默认切换',()),('空配置迁移',('--migrate',)),('重复迁移',('--migrate',))]:
            result = json.loads(invoke('config','set','credential-store','keychain',*migration))['data']
            record('凭据', label, result.get('credentialStore') == 'keychain' and result.get('migrated') == 0)
        data = json.loads(invoke('config','show'))['data']
        record('凭据','配置回读',data.get('credentialStore') == 'keychain')
        invoke('config','set','credential-store','file',rc=3)
        record('凭据','管道中拒绝明文且保留设置',json.loads(invoke('config','show'))['data']['credentialStore']=='keychain')
        subprocess.run(['expect',str(BASE/'parity-file-store.exp'),cli],env=env,cwd=home,check=True,timeout=15)
        record('凭据','终端明确选择私有文件',json.loads(invoke('config','show'))['data']['credentialStore']=='file')
        name = 'fixture-' + home.name.rsplit('-',1)[-1]
        add = {'jira-cli':['--base-url','https://example.invalid','--auth','bearer'],
               'langfuse-cli':['--host','https://example.invalid','--public-key','pk-fixture'],
               'signoz-cli':['--url','https://example.invalid']}
        invoke('profile','add',name,*add.get(cli,[]))
        token = 'parity-secret-' + name + 'x' * 8192
        via_stdin = {'jira-cli':'--token-stdin','langfuse-cli':'--secret-key-stdin','signoz-cli':'--api-key-stdin'}
        value = 'redis://:'+token+'@localhost' if cli=='redys-cli' else ('mongodb://fixture:'+token+'@localhost' if cli=='mongodb-cli' else token)
        def files_with_token(secret=token):
            return [path for path in home.rglob('*') if not path.is_symlink() and path.is_file()
                    and path.stat().st_size<1024*1024 and secret.encode() in path.read_bytes()]
        paste = value.replace(token, 'long-paste-' + 'p' * 1200)
        login = subprocess.run(['expect', str(BASE/'parity-long-login.exp'), cli, name],
                               env=dict(env, PARITY_PASTE=paste), cwd=home, timeout=15)
        record('凭据','长凭据粘贴完整且不回显',login.returncode == 0 and bool(files_with_token(paste)))
        proc = subprocess.run([str(binary),'--profile',name,'auth','login',via_stdin.get(cli,'--uri-stdin'),'--no-verify'],
                              env=env,cwd=home,input=value+'\n',capture_output=True,text=True,timeout=15)
        if proc.returncode: raise ValueError(f'{cli} fixture login failed ({proc.returncode})')
        views = invoke('config','show') + invoke('profile','show',name) + invoke('auth','status','--profile',name)
        record('凭据','登录及本地查询脱敏',all(token not in text for text in (proc.stdout,proc.stderr,views)))
        paths = files_with_token()
        record('凭据','长凭据通过管道完整替换',bool(paths) and not files_with_token(paste))
        config = Path(json.loads(invoke('config','path'))['data']['path']).resolve()
        record('凭据','明文仅在私有凭据文件',bool(paths) and all(path!=config and path.stat().st_mode & 0o077==0 for path in paths))
        for path in paths:
            before = path.read_bytes()
            output = invoke('profile', 'list', '--out-file', str(path), rc=2)
            record('导出', '托管凭据文件拒绝覆盖', not output and path.read_bytes() == before)
        alternate = ['--config-file',str(config.with_name('alternate'+config.suffix))]
        subprocess.run(['expect',str(BASE/'parity-file-store.exp'),cli,*alternate],env=env,cwd=home,check=True,timeout=15)
        invoke(*alternate,'profile','add',name,*add.get(cli,[]))
        other_secret='second-test-secret-'+name
        proc = subprocess.run([str(binary),*alternate,'--profile',name,'auth','login',via_stdin.get(cli,'--uri-stdin'),'--no-verify'],
                              env=env,cwd=home,input=value.replace(token,other_secret)+'\n',capture_output=True,text=True,timeout=15)
        if proc.returncode: raise ValueError(f'{cli} second fixture login failed ({proc.returncode})')
        record('凭据','同目录同名 profile 独立保存',bool(files_with_token()) and bool(files_with_token(other_secret)))
        kept=json.loads(invoke('config','set','credential-store','keychain'))['data']
        record('凭据','无迁移保留来源',kept['migrated']==0 and files_with_token()==paths)
        invoke('--profile',name,'auth','logout')
        record('凭据','切换后按原位置注销',not files_with_token())
        record('凭据','注销不影响另一份配置',bool(files_with_token(other_secret)))
        invoke(*alternate,'--profile',name,'auth','logout')
        record('凭据','第二份配置独立注销',not files_with_token(other_secret))
        for label, flags, target in [('默认配置', [], config), ('显式配置', alternate, Path(alternate[1]))]:
            before = target.read_bytes()
            output = invoke(*flags, 'profile', 'list', '--out-file', str(target), rc=2)
            record('导出', label + '拒绝覆盖且原文不变', not output and target.read_bytes() == before)
        lock = (config.with_name('.' + cli + '.lock') if cli in ('mongodb-cli','signoz-cli')
                else Path(str(config) + '.lock'))
        before = config.read_bytes()
        for label, target, code in [('配置锁', lock, 2), ('已有目录', home,
                {'signoz-cli':7, 'mongodb-cli':7, 'langfuse-cli':6}.get(cli, 2))]:
            output = invoke('profile', 'remove', name, '--out-file', str(target), rc=code)
            record('导出', label + '拒绝写入并保留 profile', not output and config.read_bytes() == before)
        def skill_rows(*args):
            return json.loads(invoke('skills', *args))['data']
        catalog = {row['target']: Path(row['path']) for row in skill_rows('targets')}
        shared = home / '.agents/skills'
        record('Skill','共享路径别名',all(catalog[name] == shared for name in
               'agents codex cursor gemini copilot opencode kimi qwen cline kiro zed junie amp droid kilo pi openclaw devin'.split()))
        record('Skill','专属目标目录',all(catalog[name] == home / suffix / 'skills' for name, suffix in {
            'claude':'claude', 'antigravity':'.gemini/config', 'trae-cn':'.trae-cn', 'trae':'.trae',
            'codebuddy':'.codebuddy', 'hermes':'.hermes', 'qoder':'.qoder', 'windsurf':'.codeium/windsurf'}.items()))
        custom = home / 'project space/skills'
        plan = json.loads(invoke('skills','install','--dir',str(custom),'--dry-run'))
        record('Skill','自定义目录预览',plan['command']=='skills.plan' and not custom.exists()
               and all(r['status']=='missing' for r in plan['data']))
        invoke('skills','install','--dir',str(custom),'--target','all',rc=2)
        installed = skill_rows('install','--dir',str(custom))
        record('Skill','仅安装自定义目录',len(installed)==(9 if cli=='mongodb-cli' else 1)
               and all(Path(r['path'])==custom / r['skill'] for r in installed)
               and not shared.exists() and not catalog['claude'].exists())
        record('Skill','自定义目录版本与内容',all(r['status']=='current' and r['installedVersion']==r['bundledVersion']
               for r in skill_rows('status','--dir',str(custom))))
        record('Skill','专属目标安装',all(Path(r['path']).parent==catalog['trae-cn']
               for r in skill_rows('install','--target','trae-cn')))
        record('Skill','兼容 both',skill_rows('status','--target','both')==skill_rows('status','--target','all'))
        directories = {}
        for target in ['codex','claude']:
            def skills(action):
                return json.loads(invoke('skills',action,'--target',target))['data']
            before = skills('status')
            record('Skill',target+' 目标隔离',all(s['agent']==target and s['status']=='missing' for s in before))
            active = skills('install')
            record('Skill',target+' 首次安装',all(s['status']=='installed' for s in active))
            files = [(Path(item['path']), item) for item in active]
            assert all(home in directory.resolve().parents for directory,_ in files)
            originals = {directory: (directory / 'SKILL.md').read_bytes() for directory,_ in files}
            primary = next((p for p,_ in files if p.name == cli), files[0][0])
            version = invoke('--version').strip()
            record('Skill',target+' 安装回执版本',all(s.get('skill') and s.get('bundledVersion')==version and s.get('installedVersion')==version for _,s in files))
            record('Skill',target+' 主指南与 show 一致',invoke('skills','show').rstrip() == originals[primary].decode().rstrip())
            repo = BASE.parent.parent / ('redis-cli' if cli=='redys-cli' else cli)
            src = repo / 'skills' if cli in {'jira-cli','redys-cli'} else repo / 'plugins' / cli / 'skills'
            expected_names = {s.parent.name for s in src.glob('*/SKILL.md')}
            record('Skill',target+' 完整 Skill 名单',{p.name for p,_ in files}==expected_names)
            references=[]
            for dest,_ in files:
                origin=src / dest.name
                expected={str(p.relative_to(origin)):p.read_bytes() for p in origin.rglob('*') if p.is_file() and not p.name.startswith('.')}
                if target=='claude' and cli in {'signoz-cli','mongodb-cli'}:
                    expected.pop('agents/openai.yaml',None)
                installed={str(p.relative_to(dest)):p.read_bytes() for p in dest.rglob('*') if p.is_file()}
                record('Skill',target+' '+dest.name+' 逐文件比对',expected==installed)
                headings = [line for name, content in installed.items() if name.endswith('.md')
                            for line in content.decode().splitlines() if line.startswith('# ')]
                record('Skill',target+' '+dest.name+' 英文文档标题',
                       bool(headings) and all(re.search(r'[A-Za-z]', h) and not re.search(r'[一-鿿]', h) for h in headings))
                references.extend((dest,rel) for rel in expected if rel!='SKILL.md')
            if references:
                directory,relative = references[0]
                (directory/relative).unlink()
                missing=next(s for s in skills('status') if Path(s['path'])==directory)
                record('Skill',target+' 辅助文件缺失',relative in missing['missingFiles'] and missing['status']=='different')
                repaired=next(s for s in skills('install') if Path(s['path'])==directory)
                record('Skill',target+' 辅助文件恢复',repaired['status']=='updated' and (directory/relative).read_bytes()==(src/directory.name/relative).read_bytes())
            own = primary / 'user-notes.md'
            own.write_text('local notes\n')
            for p,_ in files:
                (p/'SKILL.md').write_text('changed\n')
            record('Skill',target+' 检出本地修改',all(s['status']=='different' and 'SKILL.md' in s['changedFiles'] for s in skills('status')))
            record('Skill',target+' 修复本地修改',all(s['status']=='updated' for s in skills('install')))
            record('Skill',target+' 托管文件及本地增补',own.read_text()=='local notes\n' and all((p/'SKILL.md').read_bytes()==v for p,v in originals.items()))
            record('Skill',target+' 安装幂等',all(s['status']=='unchanged' for s in skills('install')))
            main = primary / 'SKILL.md'
            main.unlink()
            external = home / (target+'.external')
            external.write_text('external\n')
            main.symlink_to(external)
            unsafe = next(s for s in skills('status') if Path(s['path'])==primary)
            record('Skill',target+' 不可读路径',unsafe['status']=='unreadable' and 'SKILL.md' in unsafe['unreadableFiles'])
            p=subprocess.run([str(binary),'skills','install','--target',target],env=env,cwd=home,capture_output=True,timeout=20)
            record('Skill',target+' 安装保留外链目标',p.returncode!=0 and external.read_text()=='external\n' and main.is_symlink())
            directories[target] = set(originals)
        record('Skill','两个目标目录独立',directories['codex'].isdisjoint(directories['claude']))
        edited = sorted(directories['codex'])[0] / 'SKILL.md'
        edited.unlink()
        edited.write_text('keep my changes\n')
        attempt = subprocess.run([str(binary),'skills','install','--target','all'],env=env,cwd=home,capture_output=True,timeout=20)
        record('Skill','全部目标预检后再写',attempt.returncode!=0 and edited.read_text()=='keep my changes\n')

        functions = home / 'functions'
        functions.mkdir()
        contexts = dict(QUERIES, preview=PREVIEW[cli]+' --')
        (home/'contexts').write_text(''.join(f'{key}\t{value}\n' for key,value in contexts.items()))
        (functions / ('_'+cli)).write_text(invoke('completion','zsh'))
        bundled_guide = invoke('skills','show')
        for language in ['en','zh']:
            invoke('config','set','language',language)
            record('Skill',language+' 补全语言不改变指南',invoke('skills','show') == bundled_guide)
            subprocess.run(['expect',str(BASE/'parity-menu.exp'),cli],env=env,cwd=home,check=True,timeout=180)
            menus = {key:ANSI.sub('', (home/('menu-'+key)).read_text()) for key in contexts}
            flags = '\n'.join(menus[k] for k in ['global','migration','skill-flags','login-flags','doctor-flags','preview'])
            for term in TERMS:
                group,token = term['context'],term['token']
                menu = flags if group == 'flags' else menus[group]
                token_on_row = (r'(?m)^\s*(?:(?:-[A-Za-z?],?\s+)|(?:-[A-Za-z?]\s*\[))?'
                                + re.escape(token) + r'(?![\w-])[^\n]*?' + re.escape(term[language]))
                ok = bool(re.search(token_on_row,menu))
                record('zsh '+language,group+' '+token,ok)
                if not ok and args.captures:
                    out=args.captures / cli / language
                    out.mkdir(parents=True,exist_ok=True)
                    (out/(group+'.txt')).write_text(menu)
    return checks


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--bin-dir',type=Path)
    p.add_argument('--cli',choices=suite['CLIS'],action='append')
    p.add_argument('--output',type=Path,required=True)
    p.add_argument('--captures',type=Path,help='save menus that fail a wording assertion')
    args=p.parse_args()
    tools=args.cli or suite['CLIS']
    with ThreadPoolExecutor(max_workers=len(tools)) as pool:
        rows=[row for batch in pool.map(lambda name:run_one(name,args),tools) for row in batch]
    with args.output.open('w') as f:
        writer=csv.writer(f,delimiter='\t',lineterminator='\n')
        writer.writerow(('CLI','组别','断言','结果'))
        writer.writerows(rows)
    failed=[row for row in rows if row[-1]=='FAIL']
    for row in failed:
        print(' '.join(row))
    print(f'{len(rows)-len(failed)}/{len(rows)} passed')
    return int(bool(failed))


if __name__=='__main__':
    raise SystemExit(main())
