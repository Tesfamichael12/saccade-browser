# ሳኬድ (Saccade) — አጭር መግቢያ

> ይህ ጽሑፍ በአማርኛ ተናጋሪ ገና አልተረጋገጠም። ስህተት ካገኙ እባክዎ ያርሙት።
> *(This text has not been checked by a fluent speaker yet.)*

ሳኬድ የAI ረዳቶች ድረ-ገጾችን በChrome እንዲጠቀሙ ይረዳል። የገጹን አጭር እይታ ያሳያል፣ እርምጃዎችን ይፈጽማል፣ ውጤቱን ያረጋግጣል፣
እና ምን ያህል ዳታ እና ቶክን እንደተጠቀመ ያሳያል።

## መጫን

Linux፣ Rust እና Chrome ያስፈልጋሉ።

```bash
git clone https://github.com/Tesfamichael12/saccade-browser.git
cd saccade-browser
cargo install --path .
saccade doctor
```

## መጠቀም

```bash
saccade open am.wikipedia.org          # ገጽ ክፈት
saccade look --goal "ታሪክ"               # ስለ "ታሪክ" ያለውን በመጀመሪያ አሳይ
saccade click 'link:ታሪክ'               # ሙሉውን ስም በመጠቀም ተጫን
saccade receipt                        # የተጠቀመውን ዳታ አሳይ
saccade close                          # ዝጋ
```

## ማወቅ ያለብዎት

- "ክፈል"፣ "ሰርዝ" ወይም "ላክ" የሚል ቁልፍ ያለ እርስዎ ፈቃድ አይጫንም።
- ምስሎች፣ ቪዲዮዎች እና ፎንቶች በመደበኛነት አይወርዱም። ይህ ዳታ ይቆጥባል።
- የይለፍ ቃል በውጤቱ ላይ አይታይም።

ሙሉው መመሪያ በእንግሊዝኛ፦ [User Guide](guide.md)
