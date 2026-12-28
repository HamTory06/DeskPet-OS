"""Check first-press feedback during native window transitions.

Durations measure synthetic input dispatch on the host. No physical touch
latency is inferred. Run separately from the stable-frame capture suite.
"""
from time import perf_counter

from qt_ui_common import Harness, QTest, qt, touch, until, wait


def press_now(h,button):
    center=button.rect().center()
    assert h.w.childAt(button.mapTo(h.w,center)) is button
    finger=QTest.touchEvent(button,touch)
    start=perf_counter()
    finger.press(0,center,button).commit()
    qt.processEvents()
    assert button.isDown(),button.accessibleName()
    elapsed=perf_counter()-start
    finger.release(0,center,button).commit()
    qt.processEvents()
    return round(elapsed*1000,2)


def main():
    with Harness() as h:
        ui=h.w
        startup=press_now(h,h.find("설정 시작"))
        assert ui.page.stage==1
        until(lambda:h.find("뒤로"),"back")
        press_now(h,h.find("뒤로"))
        assert ui.page.stage==0
        press_now(h,h.find("오프라인으로 시작"))
        until(lambda:ui.page is ui.home_view and ui.state["setup"],"setup")
        wait(270)
        ui.settings()
        page=ui.page
        before=perf_counter()
        effect=page.graphicsEffect()
        assert effect and effect.isEnabled()
        pressed=press_now(h,h.find("개인정보"))
        assert page.tab=="privacy" and effect.isEnabled()
        total=round((perf_counter()-before)*1000,2)
        print("PASS native input handled while entering Settings, including down feedback")
        print(f"Qt host sample in ms, initial down {startup}, sidebar down {pressed}, select {total}")
        until(lambda:not effect.isEnabled(),"window settled")
        h.shot("privacy-after-arrival")
        h.press("화면과 소리")
        h.press("동작 줄이기")
        until(lambda:ui.property("reduceMotion"),"motion reduction")
        h.press("투명도 줄이기")
        until(lambda:ui.property("reduceTransparency"),"transparency reduction")
        h.close_page()
        ui.settings("display")
        effect=ui.page.graphicsEffect()
        assert effect is None or not effect.isEnabled()
        assert h.find("동작 줄이기").isChecked() and h.find("투명도 줄이기").isChecked()
        print("PASS reduced motion suppresses the window effect, both reduced settings persist")


if __name__=="__main__":
    main()
