# 모모와 OpenBot 연결하기

포함된 프로그램은 한 컴퓨터 안에서 모모와 모델 서버를 연결합니다. 모델은 포함되어 있지 않습니다.

1. 원하는 로컬 모델 서버 하나에 모델을 불러오세요. LM Studio는 1234, llama.cpp는 8080, Ollama는 11434 포트를 사용합니다. 로컬 서버에서 OpenAI 호환 대화 API를 켜고 실제 모델 ID를 확인하세요.
2. 압축을 풀고 Windows에서는 `Momo-Start.cmd`, Linux ARM64에서는 터미널에서 `./momo-start`를 실행하세요. 최초 한 번 서버 번호와 모델 ID를 입력합니다. API 키를 입력하지 마세요.
3. 처음 표시되는 연결 코드를 같은 기기의 모모 OpenBot 설정에 입력하세요. 코드는 개인용입니다. 터미널에서 Enter를 누르거나 30초가 지나면 숨겨집니다. 다시 확인하려면 `Momo-Code.cmd` 또는 `./momo-code`를 사용하세요.
4. `MOMO_ENGINE_READY`가 나오면 모모에서 OpenBot을 선택하세요. 기본 주소는 `http://127.0.0.1:4215`입니다. 모델을 자동으로 두면 이 창에서 설정한 모델을 씁니다. 모델을 바꾸려면 Ctrl+C로 종료한 뒤 `Momo-Setup.cmd` 또는 `./momo-setup`을 실행하세요.

서비스로 등록하지 않습니다. 사용 후 창에서 Ctrl+C를 누르면 종료됩니다. 다른 PC에서 켠 엔진은 Raspberry Pi의 모모와 직접 연결되지 않습니다. 두 프로그램을 같은 기기에서 실행하세요.

개인 설정은 Windows의 `%LOCALAPPDATA%\DeskPet-OpenBot`, Linux의 `$XDG_STATE_HOME/deskpet-openbot` 또는 `~/.local/state/deskpet-openbot`에 저장됩니다. 이 폴더와 연결 코드를 공유하거나 게시하지 마세요. 화면 녹화 중에는 코드를 열지 마세요.

설정한 모델에 대화와 도구 설명이 전달됩니다. 모모의 Rust 서비스가 실행 권한과 결과를 확인합니다. 모델의 제안만으로 기기 설정이나 수첩이 바뀌지 않습니다.

## English

Start an OpenAI-compatible local server with a loaded model. Extract this folder, then run `Momo-Start.cmd` or `./momo-start` in a terminal. Select the local server and enter its model ID. Use the private pairing code in Momo on this same device. Keep this window open while using OpenBot. Use the Code launcher to view the code again, the Setup launcher to change the model, and Ctrl+C to stop. Do not type provider keys into this launcher or share your pairing code.
