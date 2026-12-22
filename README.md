# AI Usage Widget

Windows 11 작업표시줄에서 Claude 계정별 사용량과 Codex·agy의 5시간 및 주간 사용량을 보여 줍니다. 마우스를 올리면 리셋 시각과 갱신 상태를 볼 수 있습니다. 우클릭 메뉴에서 Codex·agy 표시 여부와 agy 그룹을 선택할 수 있습니다.

- **Claude** — Claude Code 로그인으로 Anthropic에서 사용량을 조회합니다. 여러 계정과 Fable 주간 한도를 지원합니다.
- **Codex** — `CODEX_HOME` 또는 `%USERPROFILE%\.codex`의 로컬 세션 로그를 읽습니다. 마지막 사용 시점의 값이며, 6시간이 지나면 흐리게 표시합니다.
- **agy** — `agy usage --json`을 주기적으로 실행합니다. 기본 실행 파일은 `%USERPROFILE%\.gemini\bin\agy.exe`이며, 파일이 없으면 PATH에서 찾습니다.

설정은 `HKEY_CURRENT_USER\Software\AiUsageWidgetRs`에 저장합니다. 문자열 값 `AgyPath`로 실행 경로를 지정할 수 있으며, `AgyGroup`은 표시할 그룹 이름입니다.

오프라인 빌드는 `cmd /d /c build-xwin.cmd`로 실행합니다. 캐시된 MSVC CRT 및 Windows SDK 라이브러리와 Rust MSVC 도구 체인이 필요합니다. 결과 파일은 `target\release\ai-usage-widget.exe`입니다.

[원본 Claude Usage Widget](https://github.com/AbdoSarmini/claude-usage-widget-for-windows-taskbar) · [MIT 라이선스](LICENSE)

## 라벨 표시와 아이콘 출처

위젯을 우클릭하고 **모양 → 라벨 표시**에서 **이름**, **아이콘**(기본값), **아이콘+이름**을 선택할 수 있습니다.

- Claude 마크는 원본 위젯의 그리기 코드를 사용합니다.
- OpenAI 로고는 이 PC에 설치된 공식 Codex VS Code 확장의 SVG를 렌더링한 것입니다.
- Gemini 반짝이는 직접 그린 근사 도형입니다.

상표는 각 회사의 소유이며, 아이콘은 개인 사용 목적으로 포함했습니다.
