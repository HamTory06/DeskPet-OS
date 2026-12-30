# 배포 앱 간 전환 검사

이 검사는 다운로드한 1.0.4의 임시 사본에서 시작합니다. 가상 카드에 1.0.5의 **모모 앱**을 올리고 복귀시켜 양방향 데이터 호환성을 확인합니다. 커널과 운영체제 패키지, 시스템 관리 도구는 1.0.4가 설치한 버전으로 남습니다. 새 이미지로 카드를 덮어쓰는 검사와 구분합니다.

## 필요한 입력

- [v1.0.4](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0.4)의 `DeskPet-OS-1.0-arm64.img.xz`와 검증값
- [v1.0.5](https://github.com/HamTory06/DeskPet-OS/releases/tag/v1.0.5)의 소스, 검증한 설치 패키지의 `payload/momo` 및 같은 기반의 빌드가 끝난 Linux 작업 폴더의 `kernel`
- 일반 사용자 권한의 Linux, [빌더](../../builder/README.md)와 같은 QEMU 도구, 가상 카드와 임시 쓰기 공간을 둘 Linux 파일시스템. 원본을 풀 디렉터리에 쓰기 권한이 필요합니다.

실물 장치 경로, 사용하는 카드의 백업, 운영에 사용하는 서명 키와 자격증명은 입력으로 받지 않습니다. `previous`는 배포 당시의 원시 카드 해시와 크기를, `install`은 1.0.5의 지정한 ARM64 실행 파일을 확인합니다.

~~~sh
set -eu
umask 077
# OLD, INSTALL, WORK, OUT은 각각 이전 배포 폴더, 새 설치 폴더, 빌드 폴더, 새 결과 폴더입니다.
(cd "$OLD" && sha256sum -c DeskPet-OS-1.0-arm64.img.xz.sha256)
trial="$(mktemp -d "$WORK/rehearsal.XXXXXXXX")"
xz -dc "$OLD/DeskPet-OS-1.0-arm64.img.xz" > "$trial/original.img"
chmod 400 "$trial/original.img"
python3 -I -B -S tests/update_qa/run.py --previous "$trial/original.img" \
  --install "$INSTALL" --kernel "$WORK/kernel" --out "$OUT"
~~~

## 검사 순서

1. 기기의 상태와 화면을 조회하고 가짜 거래처 미팅·선알림, 음량, 내장 OpenBot 연결을 설정합니다. 대화 공유와 마이크·카메라는 꺼 둡니다. 가상 머신 안의 임시 메모리에서만 서명 키를 생성합니다. 공식 앱과 같은 라이선스 문서로 업데이트 파일을 만들고 검증한 뒤 개인키를 버립니다.
2. 전환을 취소했을 때 서비스가 재시작하지 않는지 확인한 다음 새 요청을 승인합니다. 서비스와 패널의 실제 실행 파일, 전환 기록과 보관 값을 대조합니다.
3. 같은 가상 카드로 다시 부팅합니다. 저장해 둔 엔진의 모델 목록을 읽고, 미팅을 한 시간 미룬 뒤 이전 버전 복귀를 한 번 취소하고 다시 승인합니다.
4. 세 번째 부팅 뒤에도 미룬 일정과 갱신된 선알림이 유지되는지 확인합니다. 매번 정상 종료한 뒤 QCOW2 무결성을 검사합니다. 전체 과정 뒤 최초 이미지와 앱의 해시를 다시 확인합니다.

시험 중에만 쓰는 서명 파일과 사용 기록은 임시 쓰기 계층에 있습니다. 결과 JSON에는 상태와 검증값만 넣습니다. 관리자의 실제 서명 절차와 신뢰할 공개키 설치는 [업데이트 안내](../../docs/OTA.md)를 참고하세요.
