---
name: rift-grid
description: macOS의 rift-grid 창 관리자로 창을 다룰 때 쓴다. 지금 어느 그리드·칸에 어떤 창이 있는지 읽고, 앱을 열어 정한 칸에 두고, 열린 창을 업무별로 칸에 정리하고, 사용자에게 보여 줄 칸으로 화면을 옮긴다. 모두 `rift-grid-cli`(짧게 `rgc`) CLI로 한다. macOS에서 창, 그리드, 칸, 워크스페이스, 타일, 레이아웃을 말하거나, `rift-grid-cli query workspaces`가 답할 때 이 스킬이다.
---

# rift-grid 다루기

rift-grid는 macOS의 타일링 창 관리자다(rift의 포크). 그리드는 9개이고, 그리드는 칸(셀)의 격자이며, 화면에는 한 번에 한 칸이 보인다. 칸 안의 창은 타일로 나뉜다. 창을 옮기기 전에 대상 창과 현재 화면을 확인한다.

`rgc`는 `rift-grid-cli`의 별칭이다(`rift-grid-cli alias install`). 없으면 `rift-grid-cli`로 부른다. 아래는 모두 `rift-grid-cli`로 적는다.

## 먼저 알아볼 것

- 먼저 `rift-grid-cli query desktop`을 실행한다. 연결된 디스플레이별로 현재 macOS Space에서 보이는 칸과 창이 있는 칸이 `workspaces`에 나온다. 빈 칸도 현재 칸이면 나온다. 디스플레이의 `is_active_context`는 기본 명령 대상, 칸의 `is_active`는 현재 칸, 창의 `is_focused`는 포커스 여부다.
- 빈 목적지까지 확인할 때는 `rift-grid-cli query workspaces --display <uuid>`를 쓴다. 각 칸에는 `name`, `grid`, `cell`, `windows`가 있다. `--display`를 빼면 포커스가 있는 디스플레이만 나온다.
- 구버전은 `rift-grid-cli query displays`로 UUID를 얻고 디스플레이마다 `query workspaces --display <uuid>`를 실행한다. 연결 오류가 나면 조작을 멈춘다.
- `rift-grid-cli <명령> --help`로 설치된 버전의 옵션을 확인한다. `rift-grid-cli skill show`는 설치된 CLI에 포함된 안내를 출력한다.

창마다 디스플레이, 그리드, 칸, 창 ID, 앱, 제목을 한 줄로 본다.

```sh
rift-grid-cli query desktop | jq -r '.[] as $d | $d.workspaces[] as $w | $w.windows[] |
  [$d.uuid, $w.grid, ($w.cell|tostring), (.id|tojson), .bundle_id, .title] | @tsv'
```

## 셈

- 그리드는 1부터 9까지 센다. 그리드 하나는 한 번에 한 디스플레이에만 있다.
- 칸은 자리로 부른다. 가운데 칸이 `0,0`이고 x는 오른쪽으로, y는 위로 커진다. 3x3의 왼쪽 위는 `-1,1`, 오른쪽 아래는 `1,-1`이다. 행과 열은 홀수라 가운데가 늘 있다. 크기는 `query workspaces`의 `cell` 값으로 안다.
- CLI에서는 `x,y`(`--cell -1,1`), JSON에서는 `[x, y]`이다.
- 칸의 이름은 "그리드·자리"(`2·-1,1`)다. 사용자가 이름을 붙인 칸은 "2·Mail"처럼 나오지만 `cell` 값은 늘 자리다.
- 창의 id는 `{"pid":…, "idx":…}`이다. `--window`에는 `idx`만 주면 된다. macOS의 창 번호는 따로 `window_server_id`로 나온다(`close`, `screencapture`에 쓴다).

## 지켜야 할 것

- **사용자의 화면과 키보드를 뺏지 않는다.** 창을 옮길 때는 `execute window move`를 쓴다. 이 명령은 화면을 그대로 둔다. 앱은 `open -g`로 뒤에서 연다. 사용자가 그렇게 하라고 했을 때만 `execute layout cell`, `execute layout grid`, `execute window focus`로 화면이나 포커스를 옮긴다.
- **창을 닫는 것은 사용자에게 묻고 한다.** `execute window close`는 Cmd+W와 같아서, 앱이 저장을 묻지 않으면 바로 닫힌다.
- **설정 파일(`~/.config/rift-grid/config.toml`)은 사용자가 말할 때만 고친다.**
- 칸 밖의 자리(3x3에서 `2,0` 같은)를 주면 아무 일도 일어나지 않는다. 옮긴 뒤에는 늘 다시 읽어서 확인한다.

## 창을 칸으로 옮기기

```sh
rift-grid-cli execute window move --cell -1,1 --grid 2 --window 4291
```

- `--grid`를 빼면 화면에 보이는 그리드의 칸이다. `--window`를 빼면 포커스된 창이다.
- 그리드가 다른 디스플레이에 있으면 창은 그 디스플레이의 그 칸으로 가고, 포커스는 원래 자리에 남는다.
- 칸에 들어간 창은 새 창처럼 칸의 타일을 나눈다.

## 앱을 열어 정한 칸에 두기

rift-grid에는 "이 칸에 열기" 명령이 없다. 연 다음 새 창을 찾아 옮긴다. 아래는 bash나 zsh에서 돈다.

```sh
(
  set -o pipefail
  ids() {
    rift-grid-cli query desktop | jq -c '
      [.[].workspaces[].windows[] | select(.bundle_id == "com.apple.TextEdit") | .id]'
  }
  before=$(ids) || exit 1
  note=$(mktemp -d)/notes.txt || exit 1
  touch "$note" && open -g -a TextEdit "$note" || exit 1
  for _ in $(seq 50); do
    after=$(ids) || exit 1
    new=$(jq -c --argjson before "$before" '. - $before' <<< "$after") || exit 1
    case $(jq length <<< "$new") in
      0) sleep 0.2 ;;
      1) rift-grid-cli execute window move --cell 0,0 --grid 3 --window "$(jq -c '.[0]' <<< "$new")"
         exit $? ;;
      *) echo "새 창이 여러 개여서 옮기지 않았다." >&2; exit 1 ;;
    esac
  done
  echo "10초 안에 새 창을 찾지 못했다." >&2
  exit 1
)
```

- 새 창은 먼저 지금 보이는 칸에 잠깐 들어갔다가 옮겨진다.
- 앱은 파일을 주어 열면 창이 확실히 생긴다. 파일 없이 열면 창 대신 파일 선택 창이 뜨는 앱(TextEdit 등)이 있고, 이미 떠 있는 앱은 새 창이 생기지 않을 수 있다. 새 창이 필요하면 그 앱의 방법(새 문서 열기, `open -na`로 새 인스턴스, 앱 자체 CLI)을 쓴다. 10초 안에 새 창이 안 보이면 사용자에게 알린다.
- 같은 앱을 늘 같은 칸에 두려면 설정의 앱 규칙(`[[virtual_workspaces.app_rules]]`의 `cell = [x, y]`, `grid = N`)이 낫다. 사용자에게 권하고, 고치는 것은 사용자가 하라고 할 때만 한다.

## 업무별로 창 정리하기

1. 위의 목록으로 지금 배치를 읽는다.
2. 창을 업무별로 어느 그리드·칸에 둘지 계획을 사용자에게 한두 줄로 말한다. 창이 많거나 어디 둘지 애매하면 먼저 묻는다.
3. `execute window move`로 하나씩 옮긴다. 여러 번 부르는 사이에 사용자가 창을 옮길 수 있으니, 옮길 때마다 결과를 확인하고 예상과 다르면 멈추고 알린다.
4. 다시 읽어서 바뀐 배치를 사용자에게 짧게 알린다.

## 사용자에게 보여 주기

사용자가 "보여 줘"라고 했을 때만 화면을 옮긴다.

- `rift-grid-cli execute layout cell 0,0 --grid 3`: 그리드 3의 가운데 칸을 그 그리드의 디스플레이에 보인다.
- `rift-grid-cli execute layout grid 3`: 그리드 3을 그 그리드가 마지막에 있던 칸으로 보인다.
- `rift-grid-cli execute window focus --window-id '{"pid":68501,"idx":4291}'`: 그 창으로 간다.

## 보이는 것 확인하기

- `screencapture -x -l <window_server_id> /tmp/w.png`: 창 하나를 찍는다. 터미널에 화면 기록 권한이 없으면 빈 그림이 나온다.
- 화면에 보이지 않는 칸의 창은 화면 밖에 있어서 찍히지 않거나 오래된 모습일 수 있다.

## 명령 요약

| 할 일 | 명령 |
| --- | --- |
| 모든 디스플레이의 현재 칸과 창 | `query desktop` |
| 디스플레이 | `query displays` |
| 칸과 창 | `query workspaces --display <uuid>` |
| 창 하나 | `query window '{"pid":…,"idx":…}'` |
| 창을 칸으로(화면 그대로) | `execute window move --cell X,Y [--grid N] [--window IDX]` |
| 칸을 화면에 | `execute layout cell X,Y [--grid N]` |
| 그리드를 화면에 | `execute layout grid N` |
| 그리드 번호 바꾸기(그 번호의 그리드와 맞바꿈, 화면 그대로; 사용자가 말할 때만) | `execute layout renumber-grid N TO` |
| 창으로 포커스 | `execute window focus --window-id '<id>'` |
| 창 닫기(묻고) | `execute window close --window-id <window_server_id>` |
