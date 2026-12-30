# DeskPet OS 1.0.4 · 앱 업데이트와 복구

모모의 Rust 앱을 새 버전으로 바꿀 때 사용하는 관리 도구입니다. 배포자가 서명한 ZIP을 로컬 관리자가 먼저 장치에 넣습니다. 인터넷에서 파일을 자동으로 내려받지 않습니다. 앱 전환 중에는 진행 중인 대화와 검색이 끊길 수 있습니다. 커널, 펌웨어와 수첩 데이터는 이 절차의 대상에서 제외됩니다.

## 화면이나 음성으로 요청하기

1. **업데이트 파일 확인해줘**라고 요청합니다. 장치에 준비된 패키지, 신뢰할 수 있는 공개키와 서명이 필요합니다.
2. **서명된 업데이트 적용해줘**라고 요청한 뒤 기기 화면에 나타난 대상을 확인하고 승인합니다. 승인 후 실제 전환은 별도 시스템 작업에서 진행됩니다. 요청이 접수되었다는 안내만으로 완료를 판단하지 마세요.
3. 모모의 화면이 다시 나타나면 **설치된 버전 알려줘**로 확인합니다. 새 앱의 응답이나 화면 준비 신호가 확인되지 않으면 직전 정상판으로 돌아갑니다.
4. 이전 버전이 필요한 경우 **이전 버전으로 돌려줘**라고 요청합니다. 화면에 표시된 직전 버전을 확인하고 승인합니다. 확인한 대상이 뒤바뀐 경우 전환이 중단되며 새 확인이 필요합니다.

이 기능은 신뢰하는 관리자가 준비한 앱만 대상으로 합니다. 주소, 임의의 파일 경로, 셸 명령, 개인키나 원격 설치 스크립트는 모모에게 보내지 마세요. 초기 이미지에는 운영용 서명 개인키와 공개키가 없습니다. 공개키가 없으면 새 패키지를 검증하거나 적용할 수 없습니다.

## 관리 경로

| 경로 | 용도 |
|---|---|
| `/usr/local/lib/deskpet/deskpet-update` | 관리자가 실행하는 Rust 업데이트 도구 |
| `/etc/deskpet/update-public.pem` | 관리자가 별도 경로로 확인한 Ed25519 공개키 |
| `/var/lib/deskpet-updates/next.zip` | 기기에서 확인할 후보 패키지 |
| `/var/lib/deskpet-updates/next.zip.sig` | 후보 ZIP에 대한 64바이트 분리 서명 |
| `/opt/deskpet/releases/1.0.4/` | 설치된 앱 실행 파일, 버전 명세와 라이선스 |
| `/opt/deskpet/current` | 현재 버전을 가리키는 상대 심볼릭 링크 |
| `/opt/deskpet/.ota/` | 전환 잠금, 비공개 사본과 state.json 저널 |
| `/var/lib/deskpet/` | 사용자별 수첩과 설정. 앱을 되돌릴 때에도 유지 |

릴리스, 앱 전환 링크, 업데이터, 공개키와 관리자 배치 폴더는 root가 소유합니다. 하위 서비스 계정이나 일반 사용자가 덮어쓸 수 없도록 그룹 및 기타 사용자의 쓰기를 금지하세요. 실행 파일과 릴리스 디렉터리는 0755, 버전 및 라이선스 문서는 0644입니다. 전환 기록 디렉터리는 0700이고 잠금과 상태 파일은 0600입니다. releases, current, .ota를 같은 Linux 파일시스템에 둡니다.

## 배포자용 서명

아래는 앞으로 발행할 1.0.5 릴리스의 예입니다. 서명용 컴퓨터에서 release 폴더에 ARM64 ELF64 실행 파일 **momo**, 버전 한 줄과 LF가 들어간 **VERSION**, 그리고 **licenses/** 아래 UTF-8 .txt, .md, .json 고지 문서를 준비합니다. 개인키와 출력 파일은 release 외부에 두세요. 계정 정보, API 키나 수첩 사본이 섞이지 않았는지 확인한 뒤 실행합니다.

~~~sh
deskpet-update build ./release 1.0.5 ./deskpet-1.0.5.zip --key /secure/deskpet-signing.pem
deskpet-update verify ./deskpet-1.0.5.zip --public-key ./publisher-public.pem
~~~

출력은 ZIP과 .zip.sig 두 파일입니다. 빌더는 기존 파일을 덮어쓰지 않습니다. 검증 전용 **--public-key** 옵션은 배포자 측 검사에만 사용합니다. 장치의 신뢰 기준을 설정할 때는 업데이트에 동봉된 키를 자동으로 받아들이지 마세요. 기기에 개인키를 복사할 필요가 없습니다.

## 로컬 관리자 점검

~~~sh
sudo /usr/local/lib/deskpet/deskpet-update status
sudo /usr/local/lib/deskpet/deskpet-update verify /var/lib/deskpet-updates/next.zip
~~~

| 결과 필드 | 해석 |
|---|---|
| active | 마지막으로 정상 가동을 확인한 앱 버전 |
| previous | 한 차례 돌아갈 수 있는 직전 정상판. 없으면 null |
| highest | 한 번이라도 정상 적용된 가장 높은 버전 |
| pending | 전환 중의 목표 버전. 정상 완료 또는 복구 후 null |
| link | 실제 현재 링크가 가리키는 버전 |
| key_present | 공개키 파일의 존재 여부. 패키지 검증의 성공 여부는 verify로 따로 확인 |
| valid, version, sha256 | verify가 반환하는 검증 결과와 후보 버전, 릴리스 파일 목록의 해시 |

기기에서 승인한 작업은 **apply-expected BUNDLE RELEASE_SHA256** 또는 **rollback-expected PREVIOUS_VERSION**을 사용합니다. 전환 잠금을 획득한 뒤 승인 당시의 정보를 다시 대조합니다. 해시는 verify가 반환한 값입니다. VERSION과 momo를 포함하는 파일별 크기 및 SHA-256 목록을 정해진 JSON 형식으로 직렬화해 계산합니다. 다운로드 파일 자체의 SHA-256과 구별하세요.

로컬 제어 서비스는 승인한 해시 또는 버전을 각각 **deskpet-apply@.service**, **deskpet-rollback@.service**의 인스턴스 이름으로 넘깁니다. [systemd 템플릿의 %i](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#Specifiers)가 해당 요청만의 승인값을 업데이터에 전달합니다. 두 서비스는 네트워크 주소 없이 로컬 소켓으로 통신하며, **deskpet-view** 보조 그룹을 통해 앱의 준비 상태를 확인합니다.

새 패키지를 적용할 때는 잠금을 보유한 상태로 비공개 사본의 서명과 압축 내용을 검증합니다. 승인 때와 버전 문자열이 같더라도 파일 내용이 달라졌다면 중단합니다. 확인한 사본에서 추출한 릴리스만 전환하므로 승인 뒤 원래 ZIP을 다른 파일로 바꾸어도 바뀐 앱이 실행되지 않습니다. 복귀 시에는 처음 표시한 previous 버전과 직전 버전의 실제 내용 해시를 모두 검사합니다. 승인 대기 중 다른 업데이트가 적용됐다면 현재 기록이 달라져 복귀 요청을 거절합니다.

직접 정비하는 관리자에게는 다음 명령도 제공됩니다. **apply**와 **rollback**은 관리자 직접 작업용입니다. 기기 사용자의 승인 정보를 넘겨야 할 때는 위의 대상 확인 명령을 사용합니다.

~~~sh
sudo /usr/local/lib/deskpet/deskpet-update apply /media/update/deskpet-1.0.5.zip
sudo /usr/local/lib/deskpet/deskpet-update status
~~~

**sudo /usr/local/lib/deskpet/deskpet-update rollback**을 실행하면 직전 정상판의 원본을 대조한 뒤 한 번만 복귀합니다. 이후 같은 배포본을 재사용하려면 최고 정상 적용 버전보다 높은 새 버전으로 다시 배포해야 합니다. 앱을 되돌리더라도 DB 변경은 되돌리지 않으므로 데이터 형식 변경에는 별도 사전 백업과 호환 계획이 필요합니다.

## 전환과 정전 복구

1. [OpenSSL Ed25519 검증](https://docs.openssl.org/3.0/man1/openssl-pkeyutl/)은 분리 서명으로 ZIP 원문 전체를 확인합니다. 서명 검증 전에는 ZIP 내용을 열지 않습니다. 전체 ZIP 160 MiB, 개별 파일 128 MiB, 압축 해제 총량 192 MiB, 명세 1 MiB, 파일 4,096개로 제한합니다. OpenSSL이 전체 원문을 메모리에서 처리하므로 여유 메모리도 필요합니다.
2. 서명이 맞아도 중복 이름, 경로 이탈, 심볼릭 링크, [서로 겹치는 압축 항목](https://docs.rs/zip/latest/zip/read/struct.ZipArchive.html#method.has_overlapping_entries), 권한이나 파일 해시 불일치, 잘못된 버전과 실행 파일 형식을 거절합니다. 검증 도구는 후보 실행 파일을 직접 실행하지 않습니다.
3. pending을 먼저 기록하고 디스크에 동기화합니다. 확인한 릴리스만 배치하고 current 링크를 한 번에 교체합니다. 기존 대상 디렉터리가 있을 때는 검증한 원문과 정확히 일치하는 경우에만 재사용합니다.
4. 업데이트 도구는 systemd에 **deskpet.service** 재시작을 요청합니다. 화면 서비스 **deskpet-kiosk.service**는 [PartOf 설정](https://www.freedesktop.org/software/systemd/man/latest/systemd.unit.html#PartOf=)에 따라 이 재시작을 함께 수행합니다. 비서는 deskpet 계정, 화면은 deskpet-display 계정으로 동작합니다. 새 세션은 바뀐 current 링크에서 실행 파일을 다시 엽니다. 업데이트 도구는 **/run/deskpet-session/momo.sock**에서 새 인스턴스 ID와 목표 버전, Rust 실행, 화면 준비 신호를 확인합니다. 서비스 명령은 건당 60초, 화면 준비는 약 120초까지 기다립니다. 실제 LCD의 광출력과 터치 위치는 별도 실측 대상입니다.
5. 전환 실패 시 이전 정상 앱의 해시와 권한을 확인한 뒤 자동 복귀합니다. 복귀까지 확인하지 못하면 pending을 보존합니다. 다음 부팅에서 **deskpet-update recover**가 앱 시작 전에 기록된 마지막 정상 버전으로 링크를 복구합니다. 이때는 외부 패키지를 받아들이거나 서비스를 직접 재시작하지 않습니다. 미완료 기록이 없으면 새 설치를 시도하지 않습니다.

복구가 실패하면 임의로 저널이나 이전 릴리스를 삭제하지 마세요. 정비 환경에서 원본 해시·파일 권한·여유 공간·복구 사본을 확인하세요.

## 재현 방법

소스의 rust/update 디렉터리에서 실행합니다.

~~~sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
~~~

Windows에서 Rust 시험 23개가 통과했습니다. 임시 디렉터리의 일회용 키로 OpenSSL 서명과 검증을 수행하고 서비스 호출과 링크 전환은 모의로 처리했습니다. 같은 버전의 서로 다른 서명 패키지 교체, 승인 후 복귀 대상 변경, 해시 불일치, 전환 잠금과 비정상 중단을 시험했습니다. Linux 단위 파일이 의도대로 함께 작동하는지 검증하려면 전환 전후의 서비스 상태와 실제 패널 프로세스의 실행 경로 및 해시도 대조해야 합니다. 실물 전원 차단과 운영 키 적용은 이 독립 시험에 포함되지 않습니다.
