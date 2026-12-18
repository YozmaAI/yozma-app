//! The dictionary everyone starts with: names and terms that speech models tend to get wrong.
//!
//! Nothing here may also be an everyday word, because the dictionary works by whole words and would
//! change it everywhere: `Uzum` is also a grape and `Humo` a bird, so those only appear with a
//! second word that makes them a name. What something sounds like is compared after turning
//! Cyrillic into Latin, so `виза` would also catch `viza`, and `зум` would catch "bir zum".

use crate::TermKind;

/// Uzbek names and words: these follow the script and apostrophe the person chose.
const WORDS: &[(&str, &[&str])] = &[
    // The country and its regions.
    ("Oʻzbekiston", &["uzbekiston", "ozbekiston"]),
    ("Toshkent", &["tashkent", "tashkand"]),
    ("Samarqand", &["samarkand", "samarkant"]),
    ("Buxoro", &["buhoro", "buxara"]),
    ("Xiva", &["hiva"]),
    ("Andijon", &["andijan"]),
    ("Fargʻona", &["fargona", "fergana"]),
    ("Namangan", &[]),
    ("Qarshi", &["karshi"]),
    ("Termiz", &["termez"]),
    ("Nukus", &[]),
    ("Navoiy", &["navoi"]),
    ("Jizzax", &["jizzah", "jizax"]),
    ("Urganch", &["urgench"]),
    ("Qoʻqon", &["qoqon", "kokand"]),
    ("Margʻilon", &["margilon", "margilan"]),
    ("Shahrisabz", &["shahrisabs"]),
    ("Chirchiq", &["chirchik"]),
    ("Angren", &[]),
    ("Olmaliq", &["almalik"]),
    ("Bekobod", &["bekabad"]),
    ("Denov", &[]),
    ("Zarafshon", &[]),
    ("Yangiyoʻl", &["yangiyol"]),
    ("Chimyon", &["chimgan"]),
    ("Surxondaryo", &["surxandaryo"]),
    ("Qashqadaryo", &["kashkadaryo"]),
    ("Sirdaryo", &[]),
    ("Xorazm", &["horazm"]),
    ("Qoraqalpogʻiston", &["karakalpakiston", "qoraqalpoqiston"]),
    // Neighbours and the world.
    ("Tojikiston", &[]),
    ("Qozogʻiston", &["qozoqiston"]),
    ("Qirgʻiziston", &["qirgiziston"]),
    ("Turkmaniston", &[]),
    ("Afgʻoniston", &["afgoniston"]),
    ("Rossiya", &[]),
    ("Turkiya", &[]),
    ("Xitoy", &["hitoy"]),
    ("Germaniya", &[]),
    ("Yaponiya", &[]),
    ("Janubiy Koreya", &[]),
    ("Yevropa", &[]),
    ("Amerika", &[]),
    ("Moskva", &[]),
    ("Istanbul", &[]),
    ("Dubay", &[]),
    // History and places.
    ("Alisher Navoiy", &[]),
    ("Amir Temur", &[]),
    ("Mirzo Ulugʻbek", &["mirzo ulugbek"]),
    ("Zahiriddin Muhammad Bobur", &[]),
    ("Abdulla Qodiriy", &[]),
    ("Abdulla Qahhor", &[]),
    ("Abdulla Oripov", &[]),
    ("Erkin Vohidov", &[]),
    ("Ibn Sino", &[]),
    ("Beruniy", &[]),
    ("Xorazmiy", &[]),
    ("Registon", &[]),
    ("Chorsu", &[]),
    ("Mustaqillik maydoni", &[]),
    ("Navroʻz", &["navruz", "navroz"]),
    ("Ramazon hayiti", &[]),
    ("Qurbon hayiti", &[]),
    // Institutions.
    ("Oliy Majlis", &[]),
    ("Vazirlar Mahkamasi", &[]),
    ("Davlat xizmatlari markazi", &[]),
    ("Soliq qoʻmitasi", &[]),
    ("Markaziy bank", &[]),
    ("Oliy sud", &[]),
    ("Toshkent davlat universiteti", &[]),
    ("Xalq banki", &[]),
    // Words the models write in a foreign spelling. No inflected forms in these lists: `vazirligi`
    // is right as it is, and turning it into `vazirlik` would break the grammar.
    ("hokimiyat", &["xokimiyat", "hokimyat"]),
    ("hokim", &["xokim"]),
    ("mahalla", &["maxalla"]),
    ("tadbirkor", &["tadbirkur"]),
    ("shartnoma", &["shartnama"]),
    ("hisobot", &["xisobot"]),
    ("hujjat", &["xujjat"]),
    ("hamkor", &["xamkor"]),
    ("hamkorlik", &["xamkorlik"]),
    ("hurmatli", &["xurmatli"]),
    ("muhim", &["muxim"]),
    ("rahmat", &["raxmat"]),
    ("assalomu alaykum", &["assalom alaykum", "asalomu alaykum"]),
    ("xayrli kun", &["hayrli kun"]),
    ("xayrli tong", &["hayrli tong"]),
    ("xizmat", &["hizmat"]),
    ("xodim", &["hodim"]),
    ("xodimlar", &["hodimlar"]),
    ("xabar", &["habar"]),
    ("toʻlov", &["tolov"]),
    ("taʼlim", &["talim"]),
    ("maʼlumot", &["malumot"]),
    ("maʼlumotlar", &["malumotlar"]),
    ("sanʼat", &["sanat"]),
    ("oʻqituvchi", &["oqituvchi"]),
    ("oʻquvchi", &["oquvchi"]),
    ("oʻzbekcha", &["ozbekcha"]),
    ("oʻzbek", &["ozbek"]),
    ("gʻoya", &["goya"]),
    ("loyiha", &["loyixa"]),
];

/// Brands and technical names: these keep their own spelling in Cyrillic text as well.
const BRANDS: &[(&str, &[&str])] = &[
    // Paying and banks.
    ("Payme", &["peymi", "peyme", "paymi"]),
    ("Uzcard", &["uzkard", "ўзкард"]),
    ("Humo karta", &["humo kard"]),
    ("Paynet", &["peynet"]),
    ("Uzum Bank", &[]),
    ("Uzum Market", &[]),
    ("Uzum Nasiya", &[]),
    ("Uzum Tezkor", &[]),
    ("Kapitalbank", &["kapital bank"]),
    ("Hamkorbank", &["hamkor bank"]),
    ("Ipoteka Bank", &[]),
    ("Asakabank", &["asaka bank"]),
    ("Agrobank", &["agro bank"]),
    ("Aloqabank", &["aloqa bank"]),
    ("Turonbank", &["turon bank"]),
    ("Trastbank", &["trast bank"]),
    ("Davr Bank", &[]),
    ("Tenge Bank", &[]),
    ("TBC Bank", &["tibisi bank"]),
    ("Anorbank", &["anor bank"]),
    ("Infinbank", &["infin bank"]),
    ("Ipak Yoʻli Bank", &["ipak yoli bank"]),
    ("Mastercard", &["masterkard"]),
    // Phones and internet.
    ("Uztelecom", &["uztelekom", "ўзтелеком"]),
    ("Beeline", &["bilayn"]),
    ("Ucell", &["yusel", "yusell"]),
    ("Mobiuz", &["mobiyuz"]),
    ("Perfectum", &["perfektum"]),
    // Shops and services.
    ("Korzinka", &[]),
    ("Makro", &[]),
    ("Artel", &[]),
    ("Mediapark", &["media park"]),
    ("Texnomart", &[]),
    ("Asaxiy", &["asahiy"]),
    ("Yandex", &["yandeks"]),
    ("Yandex Go", &["yandeks go"]),
    ("Express24", &["ekspress 24", "express 24"]),
    ("Wildberries", &["vayldberis"]),
    ("Kun.uz", &["kun uz"]),
    ("Daryo.uz", &["daryo uz"]),
    ("Gazeta.uz", &["gazeta uz"]),
    ("Qalampir.uz", &["qalampir uz"]),
    ("my.gov.uz", &["my gov uz", "may gov uz"]),
    // Cars.
    ("UzAuto Motors", &["uz auto motors", "ўзавто моторс"]),
    ("Chevrolet", &["shevrole"]),
    ("Cobalt", &["kobalt"]),
    ("Nexia", &["neksiya"]),
    ("Lacetti", &["lasetti"]),
    ("Malibu", &[]),
    ("Damas", &[]),
    ("Gentra", &["djentra", "jentra"]),
    ("BYD", &["biaydi"]),
    // Apps people talk about.
    ("Telegram", &["telegramm"]),
    ("Instagram", &["instagramm"]),
    ("Facebook", &["feysbuk"]),
    ("YouTube", &["yutub", "yutyub"]),
    ("TikTok", &["tik tok"]),
    ("WhatsApp", &["votsap", "vatsap"]),
    ("Google", &["gugl"]),
    ("Google Meet", &["gugl mit"]),
    ("Gmail", &["jimeyl", "djimeyl"]),
    ("Outlook", &["autluk"]),
    ("Excel", &["eksel", "yeksel"]),
    ("Word", &["vord"]),
    ("PowerPoint", &["pauerpoint", "pauerpoynt"]),
    ("Microsoft", &["maykrosoft"]),
    ("Windows", &["vindovs"]),
    ("Android", &[]),
    ("iPhone", &["ayfon"]),
    ("iPad", &["aypad"]),
    ("MacBook", &["makbuk"]),
    ("Apple", &["epl"]),
    ("Samsung", &[]),
    ("Xiaomi", &["syaomi"]),
    ("Huawei", &["xuavey"]),
    // Work and code.
    ("ChatGPT", &["chat gpt", "chat jipiti"]),
    ("OpenAI", &["open ai", "open ay ay"]),
    ("Claude", &["klod"]),
    ("Gemini", &["jemini", "djemini"]),
    ("GitHub", &["githab"]),
    ("GitLab", &[]),
    ("Figma", &[]),
    ("Notion", &["noushn"]),
    ("Slack", &["slek"]),
    ("Trello", &[]),
    ("Docker", &["dokker", "doker"]),
    ("Kubernetes", &["kubernetis"]),
    ("PostgreSQL", &["postgres"]),
    ("MySQL", &["may es kyu el"]),
    ("JavaScript", &["java skript", "javaskript", "djavaskript"]),
    ("TypeScript", &["tayp skript", "taypskript"]),
    ("Python", &["payton"]),
    ("React", &["reakt"]),
    ("Node.js", &["node js"]),
    ("Linux", &["linuks"]),
    ("Wi-Fi", &["wifi", "vayfay"]),
    ("Bluetooth", &["blyutuz"]),
    ("USB", &["yusb"]),
    ("PDF", &["pidief"]),
    ("API", &["ey pi ay"]),
    ("CRM", &["si er em"]),
    ("AI", &["ey ay"]),
    ("HR", &["eychar"]),
    ("KPI", &["ki pi ay", "kipiay"]),
    ("QR", &["kyuar"]),
];

/// Brands that are also what they say: "a word about an apple" stays as it was.
const COMMON_WORDS: &[&str] = &["Word", "Excel", "Outlook", "Apple", "Slack", "Windows", "Notion", "React", "Cobalt", "Android"];

pub(crate) fn is_common_word(term: &str) -> bool {
    COMMON_WORDS.contains(&term)
}

/// Every entry of the starting list.
pub fn seed_entries() -> impl Iterator<Item = (&'static str, &'static [&'static str], TermKind)> {
    let brands = BRANDS.iter().map(|(term, sounds_like)| (*term, *sounds_like, TermKind::Brand));
    let words = WORDS.iter().map(|(term, sounds_like)| (*term, *sounds_like, TermKind::Word));
    brands.chain(words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictionary::key;
    use crate::normalize_term;
    use std::collections::HashSet;

    #[test]
    fn every_term_is_a_valid_dictionary_term_and_none_comes_twice() {
        let mut seen = HashSet::new();
        for (term, _, _) in seed_entries() {
            let (_, norm) = normalize_term(term).unwrap();
            assert!(seen.insert(norm), "{term} comes twice");
        }
        assert!(seen.len() > 200, "only {} terms", seen.len());
    }

    #[test]
    fn nothing_here_is_also_an_everyday_word() {
        // Each of these would change in the middle of an ordinary sentence.
        let everyday =
            ["uzum", "humo", "anor", "olma", "ipak", "asaka", "click", "oson", "apelsin", "havas", "visa", "viza", "it", "zoom", "rust"];
        for (term, _, _) in seed_entries() {
            assert!(!everyday.contains(&key(term).as_str()), "{term}");
        }
    }

    #[test]
    fn what_something_sounds_like_is_never_a_real_word_for_something_else() {
        // Compared the way the dictionary compares, so a Cyrillic spelling cannot hide one.
        let taken: HashSet<&str> = ["rast", "zum", "viza", "jira", "treker", "xat", "asal", "klik", "vazirligi"].into();
        for (term, forms, _) in seed_entries() {
            for form in forms {
                assert!(!taken.contains(key(form).as_str()), "{term}: {form}");
            }
        }
    }

    #[test]
    fn the_ordinary_words_among_the_brands_are_really_in_the_list() {
        for word in COMMON_WORDS {
            assert!(BRANDS.iter().any(|(term, _)| term == word), "{word}");
        }
    }
}
