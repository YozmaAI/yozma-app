package app.yozma.keyboard

/**
 * The words people write most in each of the keyboard's languages, the likelier first: what is
 * suggested before the keyboard has seen the person type. Everyday words only, in lower case, and
 * Uzbek in the 2026 alphabet, as its keys are.
 */
object CommonWords {
    fun of(language: KeyboardLanguage): List<String> = when (language) {
        KeyboardLanguage.UZ_LATN -> UZBEK
        KeyboardLanguage.RU -> RUSSIAN
        KeyboardLanguage.EN -> ENGLISH
        // Not on the globe: only what the person has typed there.
        KeyboardLanguage.UZ_CYRL -> emptyList()
    }

    private val UZBEK: List<String> by lazy {
        (
            "va bu bilan uçun ham men siz sen biz ular bor yöq kerak lekin agar yaxşi rahmat salom assalomu alaykum keyin hozir " +
            "bugun ertaga keça nima qanday qaçon qayerda qayer kim nega neça qança boşqa hamma hammasi barça juda köp kam biroz " +
            "faqat hali endi yana şu şunday şuning öşa edi ekan emas mumkin bölsa böldi böladi bölgan böliş bölib qildi qildim " +
            "qilaman qiladi qiliş qilib qilgan qiling kelaman keladi keldi keldim keling keliş kelgan ketdi ketdim ketaman boraman " +
            "boradi bordi bordim boriş boring aytdi aytdim aytaman ayting aytgan körib köring kördim körişamiz körsating olaman " +
            "oldi oldim oling oliş olib beraman berdi berdim bering beriş yozaman yozdim yozing yozib yuboring yuboraman yubordim " +
            "yuborildi telefon qönğiroq xabar soat kun kuni hafta oy yil ertalab keçqurun vaqt vaqtida vaqtim döst döstim aka opa " +
            "uka singil ona ota onam otam oila uy uyda uyga iş işda işga maktab kitob dars savol javob masala muammo narx narxi pul " +
            "söm ming million böyiça haqida kabi oldin oldida yonida içida orqali balki albatta demak masalan iltimos keçirasiz xöp " +
            "mayli tuşunarli tuşundim bilmayman bilaman bilasizmi kutaman kuting kutyapman tayyor tezroq tez sekin katta kiçik " +
            "yangi eski birinçi ikkinçi oxirgi bir ikki uç tört beş olti yetti sakkiz töqqiz hujjat hujjatlar loyiha majlis uçraşuv " +
            "uçraşamiz manzil mijoz buyurtma tölov xizmat internet sayt ilova dastur kompyuter rasm video özbek özbekça özbekiston " +
            "toşkent rusça inglizça maʼlumot maʼqul taʼlim öylayman xohlayman yordam sizga menga unga bizga sizni meni uni bizni " +
            "sizning mening uning bizning"
        ).split(' ')
    }

    private val RUSSIAN: List<String> by lazy {
        (
            "не на что это ты он она мы вы они как так но да нет если или уже ещё только очень можно нужно надо будет был была были " +
            "есть привет здравствуйте спасибо пожалуйста хорошо ладно конечно понятно извините добрый доброе утро день вечер " +
            "сегодня завтра вчера сейчас потом скоро когда где куда почему зачем сколько какой какая какие кто меня тебя его её нас " +
            "вас их мне тебе ему ей нам вам им мой моя моё мои твой ваш ваша ваши наш наша наши свой этот эта эти тот всё все " +
            "всегда никогда иногда делать сделать сделаю сделали сказать сказал сказала скажите говорить написать напишите напишу " +
            "отправить отправил отправлю отправьте посмотреть посмотрите знаю знаете думаю могу можете может хочу хотите буду будем " +
            "приду приехать позвонить позвоню позвоните работа работе работать работает дом дома домой время минут час часа часов " +
            "неделя неделю месяц год деньги цена вопрос ответ проблема проект документы договор встреча встрече адрес клиент заказ " +
            "оплата сообщение телефон номер новый новая большой хороший хорошая первый второй последний другой другая один два три " +
            "четыре пять шесть семь восемь девять десять тысяч рублей сум без для после перед через вместе около также"
        ).split(' ')
    }

    private val ENGLISH: List<String> by lazy {
        (
            "the and to of in is it you that for on with this are be was have not we they he she but what all your my can will just " +
            "so if or as at by from there here hello hi hey thanks thank please okay yes no good great sorry sure morning evening " +
            "today tomorrow yesterday now later soon when where why how who which much many me him her us them our their his its " +
            "some any every other another more most very really still already again also only about after before because then than " +
            "into over know think want need make made take get got give go going come coming see look say said tell ask call send " +
            "sent sending write wrote read work working help let meet meeting talk wait waiting ready done time day week month year " +
            "hour minute home house office school friend family money price question answer problem project document address client " +
            "order payment message phone number email new old big small first second last next one two three four five six seven " +
            "eight nine ten hundred thousand could would should might must been being were does did"
        ).split(' ')
    }
}
