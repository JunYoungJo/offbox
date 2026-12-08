<div align="center">

# offbox — 로컬 코딩 에이전트의 명령을 원격에서 실행

**편집은 여기서, 빌드는 저기서.**

내 PC의 코딩 에이전트가 빌드·테스트·실행 명령을, 소스 폴더를 공유하는 원격 장비에서 실행하게 하는 CLI입니다.<br />
에이전트와 그 설정·인증은 내 PC에 남습니다. 명령의 결과는 로컬 경로와 원격 종료 코드로 돌아오고, 원격에 남는 프로세스가 없습니다.

[시작하기](#시작하기) · [에이전트 연동](#에이전트-연동) · [동작 방식](#동작-방식) · [플랫폼별 확인 상태](#플랫폼별-확인-상태) · [English](README.md)

![Status](https://img.shields.io/badge/status-in%20development-c0851a)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)
![Platform](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Linux%20%C2%B7%20Windows-lightgrey)
![Agents](https://img.shields.io/badge/agents-Claude%20Code%20%C2%B7%20Codex-5a67d8)

</div>

```console
$ cd /Volumes/src/proj
$ offbox run make test
cc -Wall -Werror -o app /Volumes/src/proj/src/main.c
/Volumes/src/proj/src/main.c:7:9: error: use of undeclared identifier 'totl'
make: *** [app] Error 1
offbox: exit 2 after 1s; log: /Users/me/Library/Logs/offbox/20261130-055019-91906.log
```

<sub>예시입니다. 컴파일러는 원격 장비에서 실행됐고, 그곳에서 이 폴더는 `/srv/src/proj`입니다. 오류에 나온 경로는 로컬 경로이고, `2`는 make의 종료 코드입니다.</sub>

## 왜 offbox인가

코딩 에이전트는 내 PC에서 쓰는 것이 가장 편합니다. 설정과 로그인, 편집기가 모두 거기에 있습니다. 반면 컴파일러나 GPU, 라이선스가 걸린 빌드 도구는 다른 장비에 있는 경우가 많습니다. 에이전트의 명령을 `ssh`로 그대로 넘기면 대체로 동작하지만, 에이전트가 알아채지 못하는 방식으로 어긋납니다. 따옴표가 두 번 해석되고, 오류 메시지의 경로가 로컬에 없는 경로이고, 종료 코드가 달라지고, 취소한 빌드가 서버에서 계속 돕니다.

offbox는 두 장비가 같은 소스 폴더를 보고 있는 구성을 위한 도구입니다. 에이전트는 파일을 로컬에서 읽고 고치고, offbox는 명령을 원격에서 실행해 그 결과를 쓸 수 있는 형태로 돌려줍니다.

- **에이전트는 내 PC에 남습니다** — 에이전트를 원격에 설치하지 않고, API 키도 원격에 두지 않습니다. 명령만 넘어갑니다.
- **에이전트가 바로 쓸 수 있는 결과** — 출력의 경로는 로컬 경로이고, 종료 코드는 원격 명령의 것이며, offbox 자체의 실패에는 고정된 이유 값이 붙습니다([종료 코드](#종료-코드)).
- **남는 것이 없습니다** — 명령이 끝나거나, 취소되거나, 연결이 끊기면 그 명령이 원격에서 시작한 프로세스를 모두 종료합니다.

## 기능

- **대응하는 폴더에서 실행** — `offbox run`은 현재 폴더와 같은 폴더인 원격 폴더에서 명령을 시작합니다. `-C <폴더>`로 다른 폴더를 지정합니다.
- **인자가 그대로 전달** — `offbox run git commit -m "a b"`는 단어 하나를 인자 하나로 넘깁니다. 셸 코드는 명시적으로 씁니다: `offbox run -c 'make && ./run-tests'`.
- **양방향 경로 변환** — 명령 안의 로컬 경로는 원격 경로로, 출력 안의 원격 경로는 로컬 경로로 바꿉니다. Windows 형식과 POSIX 형식도 서로 변환합니다.
- **명령마다 프로세스 트리 하나** — Unix에서는 프로세스 그룹, Windows에서는 Job Object가 명령이 시작한 것을 모두 묶으므로 한 번에 전부 종료합니다. 내 PC에서 20초간 신호가 없으면 연결이 끊긴 것으로 봅니다.
- **전체 출력 로그** — stderr 마지막 줄이 로그 파일을 알려 줍니다. 에이전트의 도구가 잘라 낸 부분을 다시 읽을 수 있습니다.
- **닿을 수 있는 곳이면 어디든** — target은 "저쪽에서 `offbox serve`를 시작하는 명령"입니다. 기본은 `ssh`이고, 컨테이너는 `docker exec -i`처럼 표준 입출력을 이어 주는 명령이면 됩니다.
- **에이전트용 스킬과 규칙** — `offbox install`이 Claude Code, Codex 등 에이전트에 짧은 스킬과 규칙을 설치해, 빌드 전에 `offbox where`로 확인하게 합니다. 자세한 내용은 [에이전트 연동](#에이전트-연동)에 있습니다.
- **`offbox where`** — 폴더가 공유되어 있는지, 어느 target에 속하는지를 접속하지 않고 알려 줍니다.
- **`offbox doctor`** — 접속, 각 mount의 양쪽 루트, 두 루트가 실제로 같은 폴더인지, 셸이 종료 코드를 돌려주는지를 확인합니다.
- **에이전트의 샌드박스 안에서도 동작** — 네트워크가 막힌 경우를 설치 누락이 아니라 `connect_failed`로 알리고, 기본 로그 폴더에 쓸 수 없으면 임시 폴더에 로그를 남깁니다.

## 동작 방식

```text
offbox run make test                       (현재 폴더: /Volumes/src/proj)
  → 이 폴더를 포함하는 mount와, 원격의 같은 폴더를 찾습니다
  → target의 연결 명령을 실행합니다:        ssh build-server offbox serve
  → 원격 offbox가 /srv/src/proj에서 명령을 시작하고 프로세스 트리를 감독합니다
  → 출력을 나오는 대로 전달하고, 원격 경로를 로컬 경로로 바꿉니다
  → 원격 종료 코드가 offbox의 종료 코드가 되고, stderr 마지막 줄이 로그를 알려 줍니다
```

양쪽에서 같은 프로그램이 실행됩니다. 원격 쪽은 포트를 열지 않고 연결 명령의 표준 입출력으로만 통신하므로, 그 연결의 계정이 원래 할 수 있는 일 이상을 하지 못합니다. 실행할 때마다 연결이 바이트를 바꾸지 않는지와 양쪽의 프로토콜 버전이 같은지를 확인합니다.

offbox는 파일을 복사하거나 동기화하지 않습니다. 폴더 공유는 offbox 밖에서 설정하고, `offbox doctor`가 그 결과를 확인합니다.

## 시작하기

offbox는 초기 단계입니다. 아직 배포된 빌드가 없으므로 소스에서 설치합니다.

### 필요한 것

- 두 장비가 함께 보는 폴더 하나: SMB나 NFS 공유, sshfs, 컨테이너의 폴더 연결
- ssh target의 경우: 원격 장비에 키로 로그인할 수 있어야 하고, 이 PC에 ssh 클라이언트가 있어야 합니다
- 양쪽에 같은 버전의 offbox
- 빌드에는 stable Rust

### 설치

**양쪽** 장비에서 실행합니다.

```sh
cargo install --locked --git https://github.com/JunYoungJo/offbox offbox
```

이 저장소를 받은 폴더에서는 `cargo install --path crates/cli`로 같은 프로그램을 설치합니다.

원격 장비는 비대화형 세션에서 `offbox`를 찾을 수 있어야 합니다. 찾지 못하면 설정의 `remote_bin`에 전체 경로를 적습니다.

Windows에서 Git Bash를 쓰면 [`packaging/windows/offbox`](packaging/windows/offbox)를 `offbox.exe` 옆에 복사합니다. Git Bash는 Windows 프로그램을 시작하기 전에 `/c` 같은 인자를 바꾸는데, 이 스크립트가 그 동작을 끕니다.

### 설정

설정 파일은 `~/.config/offbox/config.toml`, Windows에서는 `%APPDATA%\offbox\config.toml`, 또는 `OFFBOX_CONFIG`가 가리키는 파일입니다. ssh로 닿는 target은 명령으로 기록할 수 있고, 파일의 나머지 내용은 그대로 남습니다.

```sh
offbox doctor --ssh build-server    # 이 PC에서 로그인되는지, 원격에 같은 버전의 offbox가 있는지
offbox target add build --ssh build-server --local /Volumes/src --remote /srv/src
offbox target list
offbox target remove build
```

같은 target을 손으로 쓰면 다음과 같습니다.

```toml
[targets.build]
ssh = "build-server"            # ssh 설정의 Host 이름 또는 user@host

[[targets.build.mounts]]
local = "/Volumes/src"          # 이 PC에서 본 폴더
remote = "/srv/src"             # 원격 장비에서 본 같은 폴더
```

Windows 원격과, ssh 없이 연결하는 컨테이너의 예입니다.

```toml
[targets.winbuild]
ssh = "win-server"
shell = "powershell"            # 생략 가능. 기본값: Windows는 powershell, 그 외는 sh

[targets.winbuild.env]
MSBUILDDISABLENODEREUSE = "1"

[[targets.winbuild.mounts]]
local = 'Z:\'
remote = 'D:\src'

[targets.sandbox]
connect = ["docker", "exec", "-i", "dev", "offbox", "serve"]
shell = { name = "bash", login = true }

[[targets.sandbox.mounts]]
local = "/Users/me/work/proj"
remote = "/workspace"
```

### 확인

```console
$ offbox doctor
ok   build: connected; the remote side runs offbox 0.1.0 on Linux x86_64
ok   build: /Volumes/src and /srv/src are the same folder
ok   build: the shell sh passes exit codes on
```

실패한 줄에는 이유가 붙습니다. 예: `FAIL[not_same_folder] ...`, `FAIL[local_root_missing] ...`. `offbox doctor --json`은 같은 결과를 JSON 객체 하나로 출력합니다.

### 실행

```sh
offbox run cmake --build build -j8          # 단어 방식: 각 단어가 그대로 프로그램에 전달됩니다
offbox run -C sub/dir ctest                 # 다른 공유 폴더에서 실행
offbox run -c 'make -j8 && ./run-tests'     # target 셸의 코드
offbox where                                # 이 폴더가 공유되어 있는지, 어느 target인지
offbox path src/main.c                      # 로컬 파일의 원격 경로
```

경로 규칙과 종료 코드의 전체 설명은 `offbox --help`와 `offbox run --help`에 있습니다.

## 에이전트 연동

```sh
offbox install              # 스킬과 규칙을 홈 폴더에 설치
offbox install --project    # 현재 프로젝트 안에 설치
offbox uninstall            # offbox install이 쓴 것을 지움
```

`offbox install`이 쓰는 것:

| | Claude Code | Codex와 다른 에이전트 |
| --- | --- | --- |
| 스킬 | `~/.claude/skills/offbox/SKILL.md` | `~/.agents/skills/offbox/SKILL.md` |
| 규칙 | `~/.claude/CLAUDE.md` | Codex 폴더(`CODEX_HOME`, 없으면 `~/.codex`)의 `AGENTS.md` |

- **스킬**은 짧은 파일입니다. offbox를 언제 쓰는지, 쓰는 동안 늘 지킬 규칙을 알려 주고, 안내문은 프로그램에서 읽으라고 지시합니다. 안내문 본문은 설치된 프로그램이 출력하므로 항상 설치된 버전과 일치합니다.
- **규칙**은 `<!-- offbox:rule:start -->`와 `<!-- offbox:rule:end -->` 사이의 몇 줄입니다. 에이전트가 어떤 폴더에서 빌드, 테스트, 프로그램 실행을 하기 전에 `offbox where`를 실행하고, 공유 폴더이면 `offbox run`으로 실행하게 합니다. 그래서 공유 폴더에서는 따로 말하지 않아도 에이전트가 원격으로 실행합니다. 설정 파일이 없으면 `offbox where`는 "공유 아님"으로 답하므로, 설정 전에도 이 규칙이 다른 작업을 막지 않습니다.
- **그다음 에이전트에게 offbox 설정을 요청합니다.** 스킬이 에이전트를 설정 안내문으로 안내합니다.

```sh
offbox skills get use             # 명령을 실행하고 결과에 따라 행동하는 방법
offbox skills get setup           # 새 장비 쌍을 설정하는 단계별 절차
```

- **offbox가 쓴 것만 바꾸거나 지웁니다.** 지시 파일의 나머지 내용은 그대로 둡니다. offbox가 쓰지 않은 스킬 파일은 `--force`를 준 경우에만 덮어씁니다.
- **에이전트의 승인 설정과 훅은 사용자의 몫입니다.** offbox는 허용 규칙이나 훅을 넣지 않습니다. `offbox` 명령을 묻지 않고 실행하게 하려면 직접 넣습니다.
- **setup은 명령이 아니라 절차입니다.** setup 안내문은 단계, 각 단계의 담당(에이전트 또는 사람), 단계마다의 확인 방법을 적어 둡니다. 관리자 권한이나 비밀번호가 필요한 단계는 사람이 합니다.
- **샌드박스에서 동작하는 에이전트는 `offbox run`에 네트워크 접근이 필요합니다.** ssh를 시작하기 때문입니다. Codex는 기본적으로 네트워크를 막으며, 이때의 실패는 `connect_failed`로 나옵니다.
- **스킬이 없어도** offbox를 쓰라는 지시를 받은 에이전트는 `offbox --help`만으로 쓸 수 있습니다.

빌드를 고치는 과제 하나로 시험해 보았습니다. 프로젝트에 스킬을 설치하고 프로젝트 지침에는 offbox를 적지 않은 상태에서, Claude Code(Sonnet)와 Codex(gpt-6.2-sol) 모두 스킬을 찾아 `offbox where`로 확인한 뒤 `offbox run`으로 빌드했습니다. 공유가 끊긴 상태에서 Claude Code는 로컬에서 빌드하지 않고 멈춰서 보고했습니다. 각각 한 번씩 실행한 결과이며 성능 측정은 아닙니다.

## 종료 코드

| 코드 | 뜻 |
| --- | --- |
| 0–255 | 원격 명령의 종료 코드 |
| 1 | 원격 명령이 0–255 밖의 코드로 끝남. 실제 값은 요약 줄에 나옵니다 |
| 128+N | 원격 명령이 시그널 N으로 종료됨 |
| 130 | 이쪽에서 취소함 |
| 125 | offbox 자체의 실패. `offbox: error[<이유>]`를 봅니다 |

명령이 실행되어 끝났으면 stderr 마지막 줄은 `offbox: exit <코드> after <시간>; log: <파일>`입니다. offbox 자체가 실패했을 때는 이 줄이 없습니다.

| 이유 | 뜻 |
| --- | --- |
| `usage` | 명령 줄이 잘못됨 |
| `not_mounted` | 폴더가 공유 폴더 안에 있지 않음 |
| `unknown_target`, `ambiguous_target` | `-t`로 target을 골라야 함 |
| `connect_failed` | 원격에 닿지 못함. 샌드박스에서는 네트워크가 막힌 것 |
| `no_serve`, `version_mismatch` | 원격에 offbox가 없거나 버전이 다름 |
| `remote_folder_missing` | mount의 원격 루트가 없음 |
| `connection_lost` | 명령 실행 중에 연결이 끊김. 그 명령의 프로세스는 종료됨 |
| `config_missing`, `config_invalid` | 설정 파일 문제 |

## 알려진 한계

- 옵션에 붙여 쓴 경로(`-I/abs/include`)는 변환되지 않습니다. 띄어 쓰거나 상대 경로를 씁니다.
- 두 장비의 경로 형식이 다르면, 공백이 든 경로는 첫 공백까지만 변환됩니다.
- 원격 명령의 표준 입력은 비어 있습니다.
- 스스로 세션을 떠나는 프로세스(데몬)는 명령과 함께 종료되지 않습니다.
- 노트북이 절전에 들어가면 응답이 끊기고, 원격은 20초 뒤 명령을 종료합니다.
- 서버나 감시 프로세스를 offbox로 계속 띄워 둘 수 없습니다.

## 플랫폼별 확인 상태

| 플랫폼 | 확인한 것 | 확인하지 못한 것 |
| --- | --- | --- |
| macOS | 개발 PC에서 자동 테스트 전체(실제 `sshd`를 거치는 테스트 포함), Claude Code와 Codex 시험 실행 | 로컬이 아닌 원격 장비, 실제 네트워크 공유 |
| Linux | GitHub Actions(`ubuntu-latest`)에서 자동 테스트 전체(실제 `sshd`를 거치는 테스트 포함) | 실제 네트워크 공유, 에이전트 |
| Windows | GitHub Actions(`windows-latest`)에서 자동 테스트 전체: Job Object로 프로세스 트리 종료, `.cmd` 파일 탐색, PowerShell 스크립트의 종료 코드와 UTF-8 출력, `doctor`. Windows PC 두 대 사이의 사용: Windows 원격, 드라이브 문자로 연결한 SMB 공유, Claude Code와 Codex | Git Bash 스크립트 |

자동 테스트는 모두 양쪽이 한 장비에 있는 상태로 실행합니다. 장비 두 대 사이의 사용은 Windows PC 두 대 조합에서만 확인했습니다. OS가 다른 조합(예: Windows PC와 macOS 원격)은 경로 변환 테스트로만 확인했습니다.

## 개발

```sh
cargo test --workspace
cargo test -p offbox --test ssh_unix -- --ignored    # 127.0.0.1에 자체 sshd를 띄웁니다
cargo clippy --workspace --all-targets -- -D warnings
```

ssh 테스트는 키를 직접 만들고, 사용자의 ssh 파일은 건드리지 않습니다. 자동 테스트는 모델을 호출하지 않습니다.

| 경로 | 책임 |
| --- | --- |
| `crates/pathmap/` | 경로 형식, mount, 전체 경로와 텍스트 안 경로의 변환 |
| `crates/protocol/` | 양쪽이 주고받는 메시지와 프레임 |
| `crates/shell/` | sh와 PowerShell에 명령을 넘기는 방법 |
| `crates/supervise/` | 프로세스 트리의 시작과 종료. OS별 코드와 `unsafe`가 있는 유일한 crate |
| `crates/server/` | `offbox serve` |
| `crates/client/` | 설정, target 선택, 연결, 출력, doctor |
| `crates/cli/` | `offbox` 프로그램과 스킬 본문(`crates/cli/skills/`) |
| `crates/testkit/` | 테스트 공용 도구. 제품에 포함되지 않습니다 |

## 문서

- [English README](README.md)
- `offbox --help`, `offbox <명령> --help` — 경로 규칙, 종료 코드, 모든 옵션
- `offbox skills get use`, `offbox skills get setup` — 에이전트가 읽는 안내문: 명령 실행 방법과 새 장비 쌍의 설정 절차

## 라이선스

[MIT](LICENSE) © 2026 JunYoungJo
