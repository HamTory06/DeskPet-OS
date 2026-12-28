//! Thin local intent checks shared with the host. They restrict disclosure and
//! mutations but never grant permission to call a tool.
use crate::sources::confidential;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

pub(crate) fn live(s: &str) -> bool {
    re!(r"(?i)날씨|기온|비[가 ]*(?:오|올|내릴|예상|오는)|강수|기상(?:청|\s*(?:예보|특보|정보|현황|상황))|예보|뉴스|검색해|검색해줘|시세|환율|주가|주식|속보|최신|실시간|weather|news").is_match(s) || re!(r"(?i)\b(?:forecast|stock price|exchange rate|latest|current price|breaking news|search)\b|天気|天候|天氣|天气|株価|股价|為替|汇率|最新|ニュース|新闻|検索|搜索|雨が|下雨").is_match(s)
}
pub(crate) fn unsupported(s: &str) -> bool {
    re!(r"(?:결제|송금|이체|주문|구매|문자.{0,12}보내|메일.{0,12}보내|메시지.{0,12}전송)(?:해|줘|주|기|를 해)").is_match(s)
}
pub(crate) fn secret(s: &str) -> bool {
    re!(r"(?i)(?:^|[^a-z0-9])(?:sk-|tvly-|exa-)[\w.-]{6,}|(?:bearer|api[_ -]?key|비밀번호|password|주민등록번호)\s*[:= ]\s*\S+").is_match(s)
}
pub(crate) fn pii(s: &str) -> bool {
    re!(r"(?i)\bmy\s+(?:home address|bank account|phone number|contact info)|私の(?:電話番号|住所|口座)|我的(?:电话|住址|地址|账号|账户)").is_match(s) || re!(r"(?i)[\w.+-]+@[\w.-]+\.[a-z]{2,}|(?:^|\D)0(?:1[016789]|2|[3-6]\d)[ .-]?\d{3,4}[ .-]?\d{4}(?:$|\D)|(?:\d[ -]?){13,16}|(?:내|우리집)\s*(?:주소|연락처|계좌|전화번호)").is_match(s)
}
pub(crate) fn write_intent(s: &str) -> bool {
    re!(r"(?i)등록|기억|메모|제거|해제|저장|올려|적어|고쳐|수정|삭제|완료|취소|지워|바꿔|변경|추가|옮겨|알람|알림|알려|설정|타이머|예약|잡아|일정|수첩|깨워|보내|결제|메시지|구매|주문|송금|입금|재부팅|종료|등록|저장|remind|schedule|delete|send|pay").is_match(s) || re!(r"(?i)\b(?:save|move|change|edit|register|create|add|remove|set|write|mark|book|alert|remember|forget|alarm|timer|reminder|calendar|note)\b|予定|記憶|メモ|登録|保存|変更|追加|削除|知らせ|通知|リマイン|アラーム|予約|提醒|日程|闹钟|修改|删除|笔记|设置|设定|记住").is_match(s)
}
pub(crate) fn mutate(s: &str) -> bool {
    re!(r"(?i)등록|저장|추가|생성|지워|제거|지우|삭제|수정|변경|옮겨|취소|완료\s*처리|다시\s*열|뒤로\s*미뤄|설정|(?:(?:잡아|맞춰|울려|기억해|적어|남겨|올려|바꿔|알려|깨워)\s*(?:줘|주|해|줄|놔|두))|(?:타이머|알람|알림).{0,15}(?:맞|시작|해|설정)|\b(?:remind|schedule|create|write|set|add|delete|remove)\b").is_match(s) || re!(r"(?i)\b(?:save|move|change|edit|register|mark|book|remember|cancel|reopen|modify)\b|登録|入れて|保存|追加|削除|変更|設定|知らせ|覚えて|書いて|リマインド|アラーム|セット|取消|提醒|设置|记住|添加|保存|修改|删除|移到|记录").is_match(s)
}
pub(crate) fn lookup_only(s: &str) -> bool {
    re!(r"있는지|있(어|나|니)|언제[야인지]|뭐|알려|조회|보여|찾아|리스트|무엇|어디|몇\s*(건|개|시)|어떤|했는지").is_match(s) || re!(r"(?i)\b(?:what|which|when|where|show|find|list|check)\b|いつ|どこ|教えて|何時|ですか|什么|多少|在哪|几点|查询|查看").is_match(s)
}
pub(crate) fn action_verb(s: &str) -> bool {
    re!(r"등록|추가|저장|삭제|지워|수정|변경|맞춰|올려|설정|시작|옮겨|수정|취소|담아|기억해\s*줘|(?:전에|시|분|내일|되면|이면|오면|라고|도록)\s*알려").is_match(s) || re!(r"(?i)\b(?:add|set|create|edit|change|save|send|register|schedule|remind|delete|remove|cancel|reopen|move)\b|登録|保存|追加|削除|変更|設定|知らせ|覚えて|セット|取消|提醒|设置|添加|修改|删除|记录").is_match(s)
}
pub(crate) fn claim(s: &str) -> bool {
    re!(r"(?i)맞췄|맞추었|맞춰\s*(?:뒀|두었|놨|놓았)|울리도록\s*해\s*(?:놨|뒀)|알림을?\s*잡|(?:등록|변경|추가|알림|저장|완료|수정|삭제|설정|예약|입력|옮겨|보관|취소|기록|기억|전송|발송|결제|송금|입금|주문|처리|구매|재부팅|종료)(?:을|를|이|가)?\s*(?:완료|했|해\s*(?:두|뒀|놓|놨|드렸)|되었|됐|하였|되었습니다|했습니다|할게)|(?:알려|깨워)\s*(?:줄게|드릴게|드리겠)|(?:지웠|보냈|옮겼|잡았|적어\s*뒀|기억해\s*둘게)|\b(?:i(?:'ve| have)? )?(?:saved|deleted|scheduled|transferred|sent|purchased|booked)\b").is_match(s) || re!(r"(?i)\b(?:successfully|confirmed|completed|sent the|saved the|removed from|set (?:an?|your|the) (?:alarm|reminder|timer)|added to|booked|created (?:an?|the))\b|(?:保存|登録|設定|追加|削除|変更|予約|送信|完了|記憶|処理)(?:しました|した|済み|されました|できました|しておきました)|(?:お知らせ|通知)します|(?:已|已经|成功)(?:经|为你|帮你|替你|给你|为您|帮您|将|在)?(?:注册|设好|设置|添加|保存|修改|删除|安排|发送|提醒|完成|预订|记录|记住)").is_match(s)
}
pub(crate) fn external_action(s: &str) -> bool {
    re!(r"(?:[가-힣\s]*에게|한테).{0,24}(?:보내|전송|발송|연락|메일|문자)|(?:식당|병원|항공권|숙소|호텔|좌석|진료).{0,30}예약\s*(?:해|부탁)|(?:메시지|이메일|메일|문자|카톡).{0,16}(?:보내|전송|발송)|송금해|지금\s*결제").is_match(s) || re!(r"(?i)\b(?:transfer (?:money|funds)|buy (?:it|now)|book (?:a |an )?(?:flight|hotel|restaurant|ticket|table)|send (?:a |an )?(?:message|email|text))\b|(?:予約|送金|購入|送信|支払)(?:して|お願い)|(?:转账|付款|购买|发邮件|发短信|订票|预订酒店)").is_match(s)
}
pub(crate) fn conditional(s: &str) -> bool {
    re!(r"(?:이면|다면|하면|오면|내리면|있으면|높으면|올\s*때|경우|때만|조건|시켜주면|여부)").is_match(s) || re!(r"(?i)\b(?:if|when|unless|only if|in case)\b|場合|なら|降ったら|たら|とき|如果|假如|要是|的话|才提醒").is_match(s)
}
pub(crate) fn personal(s: &str) -> bool {
    re!(r"내\s*(?:일정|약속|스케줄|메모|기억|할\s*일|취향|선호|미팅|회의)|(?:오늘|내일|모레|다음\s*주).{0,30}(?:일정|약속|미팅|회의|할\s*일)|내가.{0,30}(?:저장|기억|좋아|선호)|(?:수첩|메모)에").is_match(s) || re!(r"(?i)\b(?:my|today.s|tomorrow.s)\s+(?:schedule|calendar|agenda|meeting|events?|appointments?|notes?|tasks?|preferences?)\b|(?:私の|今日|明日|来週).{0,15}(?:予定|会議|約束|メモ|タスク|好み)|(?:我|今天|明天|下周).{0,15}(?:日程|会议|安排|备忘|笔记|任务|喜好)").is_match(s)
}
pub(crate) fn read_question(s: &str) -> bool {
    re!(r"알려|찾아|언제|시간|어디|어느|뭐|뭔|무엇|확인|조회|있어|있나|추천|브리핑|보여|몇\s*시|말해|기억하니").is_match(s) || re!(r"(?i)\b(?:what|which|when|where|list|show|find|tell|brief|summari[sz]e|check|recommend)\b|いつ|確認|何時|どこ|教えて|予定は|見せて|まとめ|ブリーフィング|几点|什么|安排|查看|查询|简报|总结").is_match(s)
}
pub(crate) fn create_or_edit(s: &str) -> bool {
    re!(r"(?:등록|추가|수정|변경|예약|삭제|저장|설정|맞춰|생성|지워|옮겨|알림|알람|취소|미뤄|전에\s*알려|라고\s*알려)").is_match(s) || re!(r"(?i)\b(?:add|set|create|edit|change|save|register|remind|delete|remove|move)\b|登録|保存|追加|削除|変更|設定|知らせ|覚えて|セット|取消|提醒|设置|添加|修改|删除|记录").is_match(s)
}
pub(crate) fn rain(s: &str) -> bool {
    re!(r"(?:비(?:가|를)?\s*(?:오면|올|내리면|내릴|오는)|강수\s*예보)").is_match(s)
        || re!(r"(?i)\brain(?:s|y|ing)?\b|雨(?:が|なら|の|降)|下雨|降雨").is_match(s)
}
pub(crate) fn dry(s: &str) -> bool {
    re!(r"(?i)맑음|강수(?:량|확률)?\s*(?:이|은|[:：])?\s*(?:없|0+(?:\.0+)?\s*(?:%|mm))|비(?:가|는)?\s*(?:안\s*(?:오|내)|(?:오|내리|올|내릴).{0,12}(?:않|없)|없)|no rain|dry weather").is_match(s) || re!(r"(?i)no (?:chance of |sign of )?rain|(?:will|does) not rain|won.t rain|unlikely to rain|rain.{0,12}\b0\s*%|晴れ|降らない|降りません|雨なし|不会下雨|无雨|不下雨|晴天").is_match(s)
}

pub(crate) fn has_key(text: &str, keys: &Value) -> bool {
    let normalized = text.nfkc().collect::<String>();
    confidential(&normalized)
        || secret(&normalized)
        || keys
            .as_object()
            .into_iter()
            .flat_map(|k| k.values())
            .filter_map(Value::as_str)
            .any(|k| !k.is_empty() && (text.contains(k) || normalized.contains(k)))
}

pub fn validate_text(q: &str, keys: &Value) -> Result<(), String> {
    let q = q.trim();
    if !(1..=1800).contains(&q.chars().count()) {
        return Err("대화 내용을 1~1800자로 입력해 주세요.".into());
    }
    if has_key(q, keys) {
        return Err("대화에 비밀번호나 API 키를 입력하지 마세요.".into());
    }
    if unsupported(q) || re!(r"(?i)\b(?:send (?:a |an )?(?:message|email)|make a payment|transfer money|purchase now)\b").is_match(q) {
        return Err("모모는 결제, 송금이나 외부 메시지 발송을 지원하지 않아요.".into());
    }
    Ok(())
}

pub fn validate_external(q: &str) -> Result<bool, String> {
    let normalized = q.nfkc().collect::<String>();
    if external_action(&normalized) || unsupported(&normalized) {
        return Err("외부 예약, 연락, 전송은 지원하지 않아요. 수첩에 남기려면 일정이나 메모로 요청해 주세요.".into());
    }
    Ok(pii(&normalized))
}

pub(crate) fn requires_receipt(s: &str) -> bool {
    claim(s) || re!(r"(?i)(등록|변경|저장|수정|삭제|처리|발송|예약|결제)\s*(해\s*놨|해\s*두었|했어|마쳤|완료|할게)|\b(?:emailed|paid|ordered|submitted)\b").is_match(s)
}

pub(crate) fn intent_to_write(s: &str) -> bool {
    !s.is_empty() && mutate(s)
        && (!lookup_only(s) || action_verb(s))
        && !re!(r"(?:하지|지우지|저장하지|삭제하지|바꾸지|보내지)\s*(?:마|말|않)|\b(?i:do not|don't|never)\b|しないで|やめて|不要|别再").is_match(s)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn intent_and_privacy() {
        assert!(validate_text("메모를 내일 적어 줘", &json!({})).is_ok());
        assert!(validate_text(
            "인증값 demo-pinned-value",
            &json!({"openai":"demo-pinned-value"})
        )
        .is_err());
        assert!(validate_text("메일 보내줘", &json!({})).is_err());
        assert!(validate_external("식당에 좌석 예약해 줘").is_err());
        assert!(validate_external("연락처 qa@example.org에 대해 알려줘").unwrap());
        assert!(validate_external("０１０－１２３４－５６７８로 등록").unwrap());
        assert!(!validate_external("오늘 시간표 알려줘").unwrap());
        assert!(intent_to_write("내일 오후 3시에 거래처 미팅 등록해줘."));
        assert!(intent_to_write("그거 30분 전에 알려줘."));
        assert!(intent_to_write(
            "비가 오면 아침 8시에 우산 챙기라고 알려줘."
        ));
        assert!(!intent_to_write("내일 일정이 있는지 알려줘"));
        assert!(!intent_to_write("일정 삭제하지 마"));
        assert!(requires_receipt("내일 9시로 등록했어요."));
        assert!(requires_receipt("I have scheduled the meeting."));
        assert!(!live("내일 오전 7시에 기상 알람 맞춰줘"));
    }
}
