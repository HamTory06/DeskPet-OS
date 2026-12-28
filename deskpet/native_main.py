"""Native desktop and Pi panel. No TCP listener is started by either frontend."""
from __future__ import annotations

import os
import signal
import sys


def run(transport, *, simulator, mock_audio=False):
    if not simulator:
        os.environ["QT_QPA_PLATFORM"]="wayland"
        os.environ["QT_WAYLAND_DISABLE_WINDOWDECORATION"]="1"
        os.environ["QT_SCALE_FACTOR"]="1"
        os.environ["QT_AUTO_SCREEN_SCALE_FACTOR"]="0"
    from PySide6.QtCore import QCoreApplication, Qt, QLocale
    from PySide6.QtWidgets import QApplication
    from .native_bridge import NativeBridge
    from .native_ui import MomoWindow
    QCoreApplication.setAttribute(Qt.ApplicationAttribute.AA_SynthesizeMouseForUnhandledTouchEvents,True)
    QLocale.setDefault(QLocale(QLocale.Language.Korean,QLocale.Country.SouthKorea))
    qt=QApplication([sys.argv[0]])
    qt.setOrganizationName("DeskPet")
    qt.setApplicationName("DeskPet")
    qt.setApplicationDisplayName("모모 · DeskPet OS 1.0")
    bridge=NativeBridge(transport)
    window=MomoWindow(bridge,simulator=simulator,audio_device="mock" if mock_audio else "auto")
    signal.signal(signal.SIGINT,lambda *_:qt.quit())
    signal.signal(signal.SIGTERM,lambda *_:qt.quit())
    if simulator:
        window.show()
    else:
        window.showFullScreen()
    bridge.start()
    try:
        return qt.exec()
    finally:
        if not window.closing:
            window.close()
        bridge.close()
