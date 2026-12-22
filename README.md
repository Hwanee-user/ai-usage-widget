# AI Usage Widget

Windows 11 작업표시줄 시계 옆에 **Claude · Codex · agy(Antigravity CLI)** 의 5시간 / 주간 사용량을 보여 주는 위젯입니다.
[Claude Usage Widget](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar)(MIT)을 포크해 Codex와 agy를 더하고, 메뉴와 툴팁을 한국어로 바꿨습니다.

*A fork of Claude Usage Widget that also shows Codex CLI and Antigravity CLI (agy) usage on the Windows 11 taskbar. UI in Korean.*

![Windows 11 작업표시줄에 위젯이 떠 있는 예시 화면](docs/example-desktop.png)

*이해를 돕기 위해 그린 예시 화면입니다. 숫자는 가상의 값입니다. 아래는 실제 위젯을 캡처한 모습입니다.*

| 아이콘 (기본) | 아이콘+이름 |
| --- | --- |
| ![아이콘 모드](docs/screenshot-icons.png) | ![아이콘+이름 모드](docs/screenshot-icons-names.png) |

## 다운로드

**[ai-usage-widget.exe 내려받기](https://github.com/Hwanee-user/ai-usage-widget/releases/latest/download/ai-usage-widget.exe)** · [모든 버전](https://github.com/Hwanee-user/ai-usage-widget/releases)

설치 과정은 없습니다. 계속 둘 폴더로 옮긴 뒤 실행하세요. 쓰는 도구에 로그인돼 있어야 사용량이 나옵니다.

## 보여 주는 것

| 줄 | 읽는 곳 | 참고 |
| --- | --- | --- |
| Claude | Claude Code 로그인으로 Anthropic 사용량 조회 (원본과 같은 방식) | 여러 계정, Fable 주간 한도 지원. 토큰 갱신도 원본처럼 Claude Code와 같은 잠금 규칙으로 처리 |
| Codex | `CODEX_HOME` 또는 `%USERPROFILE%\.codex`의 로컬 세션 기록 | 인터넷 요청 없음. **codex를 마지막으로 쓴 시점의 값**이며 6시간이 지나면 흐리게 표시 |
| agy | `agy usage --json`을 주기적으로 실행 | 기본 경로 `%USERPROFILE%\.gemini\bin\agy.exe`, 없으면 PATH에서 찾음. Gemini 그룹 기준으로 표시. 없으면 첫 그룹을 쓰고, 나머지 그룹은 툴팁에 표시 |

- 75% 넘으면 주황, 95% 넘으면 빨강. 마우스를 올리면 리셋 시각과 갱신 상태가 나옵니다.
- 우클릭 메뉴는 위에서부터 ‘지금 새로고침’, ‘표시할 AI’, ‘보기 설정’, ‘새로고침 간격’, ‘로그인·계정’, ‘Windows 시작 시 실행’, ‘끝내기’ 순입니다. 개발용 빌드에서는 ‘끝내기’ 위에 ‘가상 데이터 사용 (개발용)’이 표시됩니다.
- ‘표시할 AI’에서 Claude, Codex, agy를 각각 켜거나 끌 수 있습니다.
- ‘보기 설정’에서 라벨(이름 / 아이콘 / 아이콘+이름, 기본값은 아이콘), 글자 크기, 아이콘 크기, 남은 양으로 보기, 링으로 보기, Fable 한도 표시, 왼쪽에 표시(세로 작업표시줄에서는 위쪽에 표시)를 설정할 수 있습니다.
- ‘로그인·계정’에는 각 도구의 로그인 메뉴와 ‘Claude 계정 추가…’가 있습니다. Claude 계정이 두 개 이상이면 계정별 삭제 항목이 표시되고, claude-swap이 설치되어 있으면 계정 전환 항목이 표시됩니다.
- 설정은 `HKEY_CURRENT_USER\Software\AiUsageWidgetRs`에 저장됩니다(`AgyPath`로 agy 경로 지정 가능).
- 원본과 달리 **자동 업데이트 기능은 뺐습니다.**

### 처음 실행할 때

- 첫 실행 때 로그인·기록이 없는 도구 줄은 자동으로 숨깁니다. 우클릭 메뉴의 ‘표시할 AI’에서 다시 켤 수 있습니다. 세 도구 모두 설정되지 않았으면 안내 창이 뜹니다.
- 우클릭 메뉴의 ‘로그인·계정’에서 공식 도구를 실행하거나 설치 페이지를 열 수 있습니다. VS Code 확장으로 설치한 Claude Code도 찾습니다. 위젯은 직접 로그인하지 않고 공식 도구의 로그인 정보만 읽습니다. Codex는 로그인 후 질문을 한 번 보내야 사용 기록이 생겨 표시됩니다.
- 서명되지 않은 exe라 처음 실행할 때 Windows SmartScreen 경고가 나올 수 있습니다(‘추가 정보 → 실행’). ‘Windows 시작 시 실행’은 현재 exe 위치를 등록하므로 고정 폴더에 옮긴 뒤 켜세요.

## 필요 조건

- Windows 11
- 쓰려는 도구에 로그인된 상태: Claude Code(구독 계정), Codex CLI, Antigravity CLI(`agy`). 없는 도구는 메뉴에서 끄면 됩니다.

## 빌드

Rust MSVC 툴체인이 필요합니다.

### Visual Studio Build Tools가 있으면

```bat
cargo build --release
```

### Build Tools 없이 (cargo-xwin으로 MSVC 라이브러리만 받아서)

```bat
cargo xwin cache xwin
cargo vendor --versioned-dirs vendor > .cargo\config.toml
build-xwin.cmd
```

`build-xwin.cmd`는 Rust에 들어 있는 `rust-lld`로 링크하고, `vendor/`를 써서 오프라인으로 빌드합니다. 결과는 `target\release\ai-usage-widget.exe`입니다.

## 아이콘

- Claude 마크: 원본 위젯의 그리기 코드
- Codex 아이콘: 꽃잎 6장 도형을 직접 그림 (`assets/svg/openai.svg`)
- agy 아이콘: 4각 반짝이 도형을 직접 그림 (`assets/svg/gemini.svg`)

## 고지

비공식 개인 프로젝트이며 Anthropic, OpenAI, Google과 관련이 없고 이들의 승인을 받지 않았습니다.
Claude, Codex, ChatGPT, Gemini, Antigravity는 각 회사의 상표입니다.
사용량은 각 도구가 쓰는 것과 같은 경로(로그인 정보, 로컬 기록, 공식 CLI)로 읽으며, 로그인 정보는 PC 밖으로 보내지 않습니다(Claude 사용량 조회 요청 제외).

## 라이선스

[MIT](LICENSE). 원본 저작권 표시를 유지합니다.
