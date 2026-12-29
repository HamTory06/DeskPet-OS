# DeskPet Update 1.0.1

Rust 네이티브 앱의 서명, 오프라인 검증, 교체와 복구를 담당합니다. 운영체제와 펌웨어, 커널, 수첩 DB 및 사용자 설정은 교체하지 않습니다. 장치에서는 Linux용 **deskpet-update**와 시스템 OpenSSL을 사용합니다. 업데이트 서버나 예약 작업은 없습니다.

## 배포용 디렉터리

- 장치 시작 링크 **/opt/deskpet/current**는 **releases/1.0.3**처럼 상대 경로를 가리킵니다. 모든 릴리스 파일과 디렉터리의 소유자는 root입니다. 디렉터리는 0755, 실행 파일 momo는 0755, 다른 파일은 0644를 사용합니다.
- **momo**는 실행 진입점이 있는 ARM64 리틀엔디언 ELF64 파일입니다. 업데이트 도구는 검증 중에 후보 실행 파일을 직접 실행하지 않습니다. 실제 전환 시에는 systemd가 서비스를 다시 시작합니다.
- **VERSION**은 서명할 버전의 ASCII 문자열과 LF 한 개입니다. 예를 들어 1.0.4와 줄바꿈의 조합입니다.
- **licenses/** 아래에는 UTF-8 .txt, .md, .json 형식의 고지 파일을 한 개 이상 둡니다. 파일명은 영문, 숫자, 밑줄로 시작하고 점, 빼기, 더하기도 사용할 수 있습니다. 심볼릭 링크·특수 파일·숨김 파일·경로 이탈·대소문자 충돌은 거절합니다.
- 파일은 최대 4,096개, 개별 128 MiB, 해제 총량 192 MiB, ZIP 160 MiB, 명세 1 MiB입니다. 용량은 이 범위 안에서만 처리합니다. OpenSSL의 Ed25519 연산은 입력 전체를 메모리에 읽으므로 여유 RAM도 필요합니다.

## 오프라인 서명과 검사

서명 개인키는 장치나 배포 폴더에 넣지 않습니다. 발행자는 서명 컴퓨터에 별도 보관한 Ed25519 개인키로 승인된 파일을 서명합니다. Linux에서는 개인키 권한을 소유자 전용으로 제한하세요. Windows에서 서명할 때는 Git for Windows의 OpenSSL을 사용합니다.

~~~sh
deskpet-update build ./release 1.0.4 ./deskpet-1.0.4.zip --key /secure/deskpet-signing.pem
deskpet-update verify ./deskpet-1.0.4.zip --public-key ./publisher-public.pem
~~~

출력은 ZIP과 그 옆의 **.zip.sig** 파일입니다. 기존 파일이 있으면 덮어쓰지 않습니다. ZIP 내부에는 파일별 SHA-256, 크기 및 버전을 담은 **manifest.json**이 있습니다. 형식 이름은 **deskpet-rust-app-1**입니다. 이 앱의 릴리스 디렉터리와 이전 Python 패키지의 구조는 서로 다릅니다.

외부에서 전달받은 공개키로 확인하는 작업은 오프라인 검사 전용입니다. **apply**에는 별도 공개키를 지정할 수 없습니다. 실제 장치의 신뢰 기준은 로컬 관리자가 독립적인 경로로 확인해 등록한 **/etc/deskpet/update-public.pem**입니다. 등록된 키가 없으면 새 업데이트를 설치할 수 없습니다.

## 장치의 로컬 관리자 명령

실제 릴리스로 배포된 파일의 버전과 변경 내역을 검토하고, 사용자와 대화 중인 경우 작업을 마친 뒤 실행하세요. 아래는 미래의 서명된 1.0.4 파일을 가정한 예시입니다.

~~~sh
sudo /usr/local/lib/deskpet/deskpet-update status
sudo /usr/local/lib/deskpet/deskpet-update verify /media/update/deskpet-1.0.4.zip
sudo /usr/local/lib/deskpet/deskpet-update apply /media/update/deskpet-1.0.4.zip
sudo /usr/local/lib/deskpet/deskpet-update status
~~~

서명이 별도 이름으로 전달되면 verify 또는 apply에 **--signature 경로**를 지정할 수 있습니다. 성공 시 JSON의 ok가 true이고 종료 코드가 0입니다. 실패 시 종료 코드가 1이고 파일 내용이나 키 원문은 출력하지 않습니다.

**sudo /usr/local/lib/deskpet/deskpet-update rollback**은 이전에 정상 확인된 직전 버전 한 번만 되돌립니다. 복귀 후 최고 적용 버전은 유지하므로 같은 파일이나 더 오래된 배포본은 재설치하지 않습니다. 새 파일의 버전은 과거 최고 버전보다 높아야 합니다.

## 기기에서 승인한 대상을 고정하는 명령

사용자가 기기 앞에서 업데이트나 복귀를 확인한 경우에는 다음 두 명령을 사용합니다. 확인 시점의 값을 개별 systemd 작업 인자로 보존합니다. 시작할 때 다시 조회한 새 값으로 교체하면 이전 확인의 의미가 사라집니다.

- **apply-expected BUNDLE RELEASE_SHA256**은 승인 당시 verify 결과의 sha256을 64자리 소문자 16진수로 받습니다. 이 값은 VERSION과 momo가 포함된 파일별 크기·해시 목록의 SHA-256입니다. ZIP 전송 파일 체크섬과 용도가 다릅니다. 고정된 공개키 및 같은 위치의 .sig 서명만 허용합니다. 관리자 소유·권한을 확인하고 전환 잠금을 유지한 채 ZIP의 비공개 사본을 검증합니다. 사용자 확인 전의 값과 한 글자라도 다르면 중단합니다. 확인한 사본에서 푼 파일만 활성화합니다.
- **rollback-expected PREVIOUS_VERSION**은 승인 당시 status의 previous 값을 받습니다. 전환 잠금을 보유한 상태에서 현재 직전 버전의 문자열이 정확히 일치하는지 대조합니다. 실제 파일의 해시와 권한도 저장된 복구 기록과 일치해야 합니다. 전환 도중 확인 대상이 바뀌면 사용자의 새 승인이 필요합니다.

허용된 원본이 변경됐거나 다른 전환 작업이 진행 중이면 새 저널 상태나 릴리스를 저장하지 않습니다. 사용자 확인값은 신뢰할 수 있는 로컬 제어 계층에서 전달해야 합니다. 이 인자는 운영체제 권한이나 사용자 확인 자체를 증명하는 암호가 아닙니다. 관리자가 터미널에서 직접 실행하는 apply와 rollback도 계속 제공합니다.

## 검증 및 중단 시 처리

1. 장치에서 **/opt/deskpet/.ota** 전용 폴더를 0700으로 유지하고, 파일 잠금으로 동시 전환을 막습니다. 공개키·서명·ZIP의 고정 사본을 사용합니다. ZIP은 전체 분리 서명을 검증한 뒤 개봉합니다. [OpenSSL pkeyutl의 Ed25519 동작](https://docs.openssl.org/3.0/man1/openssl-pkeyutl/)을 따릅니다.
2. 서명된 자료라도 경로와 파일 형식, 크기, 중복, 겹치는 ZIP 항목, 권한, 명세와 SHA-256을 확인합니다. [zip 크레이트의 항목 검사](https://docs.rs/zip/latest/zip/read/struct.ZipArchive.html#method.has_overlapping_entries)를 사용하며 임의의 압축 내부 경로를 그대로 풀지 않습니다.
3. 새 릴리스가 검증된 뒤 전환 중 상태를 **.ota/state.json**에 먼저 기록하고 동기화합니다. 이미 존재하는 버전은 내용과 권한이 정확하게 일치할 때만 재사용합니다. 동일한 Linux 파일시스템에서 릴리스와 링크를 전환합니다.
4. 고정된 **deskpet.service**를 systemd로 재시작합니다. 앱의 전용 비권한 계정으로 실행한 프로세스에만 연결합니다. **/run/deskpet-session/momo.sock**에 길이를 제한한 health 요청을 보내 새 인스턴스, 버전, Rust 런타임, 모모의 화면 준비 신호를 확인합니다. 서비스 명령은 건당 60초, 화면은 약 120초까지 기다립니다. DSI 실제 광출력이나 터치 정확도는 별도로 측정해야 합니다.
5. 확인에 실패하면 직전 정상판의 기록된 해시와 파일 권한을 확인하고 자동 복귀합니다. 자동 복귀까지 실패하면 전환 중 상태가 남습니다. 복구 절차에는 이미 검증된 기존 파일만 사용할 수 있습니다.
6. 부팅 중에는 앱 시작 전에 **deskpet-update recover**를 한 번 실행합니다. 전환 중 기록이 있으면 마지막 정상판으로 링크를 되돌립니다. 이 명령은 서비스 재시작을 호출하지 않습니다. 기록이 없으면 공개키 없이도 일반 부팅을 계속할 수 있습니다. 자동 적용을 다시 시도하지 않습니다.

과거 버전과 전원 차단으로 남은 임시 사본을 자동 삭제하지 않습니다. 디스크 여유와 복구 가능한 백업을 확인하세요. 앱 버전이 바뀌어도 DB는 그대로이므로 호환되지 않는 스키마 변경은 별도 이전 및 복구 절차가 필요합니다.

## 개발 검증

~~~sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --release --locked
~~~

회귀 시험은 일회용 키, 임시 경로와 가짜 서비스를 사용합니다. 서명 연산은 실제 OpenSSL에서 수행합니다. Windows에서는 링크 교체 동작을 임시 포인터 파일로 대체합니다. Linux에서는 실제 심볼릭 링크와 파일 권한, 디렉터리 동기화를 시험할 수 있습니다. 전원 중단은 전환 기록과 링크 상태를 재현한 시험이고 실물 전원 차단과 다른 조건입니다.
