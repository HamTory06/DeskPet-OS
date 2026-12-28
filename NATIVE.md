# DeskPet OS 1.0 네이티브 화면 규약

Pi 5의 전용 OS 화면은 PySide6의 Qt Widgets와 QPainter로 렌더링한다. QtWebEngine, WebView, HTML, 자바스크립트, Chromium, localhost HTTP 서버를 제품에서 사용하지 않는다. Pi에서는 입력과 회전을 처리하는 전용 labwc Wayland 세션만 실행한다. PC 시뮬레이터는 독립 네이티브 창을 연다.

## 프로그램 경계

- deskpet.native_ui.MomoWindow(bridge, *, simulator=True) 생성 후 native_main이 showFullScreen(Pi) 또는 show(PC), bridge.start()를 실행한다. 창을 닫을 때 네이티브 오디오를 해제하고 native_main이 bridge.close() 호출을 담당한다.
- bridge.stateChanged.connect(slot)에서 상태 dict를 받고, bridge.event.connect(slot)에서 {type:...} 이벤트 한 건을 받는다. 두 시그널 모두 GUI 스레드에서 전달한다. bridge.refresh()로 상태 재조회, bridge.ready()로 첫 프레임 표시를 한 번 알린다. 30초 이내 주기적 상태 확인은 브리지에서 맡는다.
- bridge.request(action: str, data: dict | None = None, done=None, failed=None)는 비동기다. 정상 응답의 done(result: dict)에는 ok=true가 포함된다. 처리 실패는 failed(message: str)로 전달한다. 이벤트의 refresh는 브리지가 최신 상태를 가져오는 동작까지 담당한다. 승인 제안은 즉시 pending으로 반환될 수 있다. 카메라와 음성은 데이터 전송 허용 여부와 실제 사용 상태를 구분한다.
- MomoWindow의 ui.call(...)은 같은 인자를 사용한다. 각 화면은 내부에서 이 어댑터를 통해 요청한다. native_audio.NativeAudio는 ui.call을 사용한다.
- 상태와 요청·이벤트의 나머지 이름은 CONTRACT.md의 수첩, 설정, 음성 계약을 따른다. pcm은 Base64 PCM16LE mono 24kHz, 160ms 단위 7680바이트. played는 ms를 전달한다. 동의창과 input_hold.active가 모두 해제된 후에만 입력을 재개한다.
- Pi는 서비스 소유의 파일 소켓을 쓰고 연결자 UID와 메시지 크기를 확인한다. Windows는 동일한 앱과 로컬 스레드 큐를 사용한다. 네트워크를 열지 않아도 기기 기능을 전부 사용할 수 있다. 인터넷은 승인한 외부 API와 MCP 통신에 필요하다.
- Python 3.11 이상, Qt 6.8.2 이상. 공식 Raspberry Pi OS Lite Trixie 64비트와 Windows x64를 대상으로 한다. 개발과 시험은 키나 개인 데이터가 없는 전용 폴더를 사용한다.
