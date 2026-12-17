# گزارش اعتبارسنجی فاز ۲ — MSA-01: حمله First-Depositor / Inflation به استخر نقدینگی (Liq Pool)

- **هدف**: `marinade-finance/liquid-staking-program`
- **کامیت دقیق هدف**: `5948b2f5f479671070f327d36917ea780c89012f` (2026-12-10) — بدون هیچ جایگزینی
- **تاریخ اعتبارسنجی**: 2026-12-17
- **محدوده تست**: فقط local validator / fork محلی ایزوله (طبق قواعد Immunefi؛ هیچ تراکنشی روی Mainnet یا Testnet عمومی ارسال نشده است)
- **ماهیت سند**: این سند «اثبات سطح-کد + مدل حسابداری با حساب صحیح دقیق + ابزار/تلاش‌های واقعی محیط» است. **هیچ تست on-chain اجرا نشده است** و هیچ خروجی validator یا امضای تراکنشی در این سند وجود ندارد.

> **طبقه‌بندی نهایی (دقیقاً یک مورد): `BLOCKED — ENVIRONMENT / TOOLCHAIN`**
> (به‌روشنی در بخش ۱ و ۵ توضیح داده شده: ابزار ساخت/اجرا در این محیط به‌طور کامل در دسترس نیست؛ اثبات اجرایی on-chain طبق قواعد صداقت متوقف شد. وضعیت سطح-کد/ریاضی: مسیر حمله عیناً در کد وجود دارد و اعداد به‌طور دقیق اثبات شده‌اند — بخش ۳ و ۸.)

---

## ۱. خلاصه مدیریتی (Executive Summary)

1. **مسیر آسیب‌پذیری در کد واقعی وجود دارد و کامل بازسازی شد.** در `add_liquidity`، تعداد سهم‌های صادرشده با `shares_from_value(lamports, total_liq_pool_value, lp_supply)` محاسبه می‌شود (`add_liquidity.rs:114`) که برای `lp_supply > 0` برابر `floor(v·S/T)` است (`calc.rs:24-31`). **هیچ بررسی `shares_for_user >= 1` وجود ندارد** و `mint_to(shares_for_user)` در خط ۱۴۷ فراخوانی می‌شود. چون `liq_pool_sol_leg_pda` یک `SystemAccount` است (`add_liquidity.rs:44`)، **هر کسی می‌تواند با یک انتقال ساده System Program SOL مستقیماً به آن واریز کند (donation)** و مقدار `total_liq_pool_value` را باد کند (`add_liquidity.rs:103-105`). نتیجه: مهاجمی که سهم‌های اولیه را دارد، با donation بالای آستانه، سهمِ صفرشده (صفر LP) برای قربانی mint می‌شود و مهاجم با `remove_liquidity` کل مبلغ قربانی را برمی‌دارد.
2. **`mint_to(0)` عملاً موفق است.** این نکته از **سورس واقعی نسخه دقیق وابستگی‌ها** تأیید شد (نه از حافظه): `spl-token v7.0.0` (همان نسخه resolved در `Cargo.lock` پروژه) در `processor.rs:562-565` شاخه `if amount == 0` را صریحاً مجاز می‌کند؛ `anchor-spl v0.31.1` (`spl/src/token.rs:59-77`) فقط یک CPI wrapper نازک است و `spl_token::instruction::mint_to` (`instruction.rs:1087-1114`) هیچ بررسی مثبت‌بودن مقدار ندارد. یعنی کل زنجیره mint_to(0) **بدون هیچ مانعی** است.
3. **ریاضیات دقیق (نه تقریبی) اثبات می‌کند**: برای استخر تازه با `A=1` lamport سهم اولیه، هر donation با `D ≥ v` باعث `shares_for_user = 0` برای قربانیِ `v` می‌شود؛ و چون مهاجم تنها LP است، **donation به‌طور کامل به او بازگردانده می‌شود** (هزینه واقعی حمله فقط کارمزد تراکنش است). خروجی مدل (شبیه‌سازی حساب صحیح دقیق، بخش ۷): زیان قربانی = ۱۰ SOL و سود مهاجم = ۱۰ SOL در پایه‌ترین سناریو — بدون حتی یک lamport انحراف.
4. **ناکافی بودن رفعِ حداقل-سهم اثبات شد**: `require_gte!(shares_for_user, 1)` سرقتِ «سهم صفر» را می‌بندد اما **سرقت جزئیِ Rounding تا ~۵۰٪ مبلغ قربانی** باقی می‌ماند (مدل: ۲۴٪ در `S=1`؛ فاز ۲۰۰هزارحالتی بدترین کسر را **۴۹.۹۷٪** یافت — bound تحلیلی: `loss < v/2` برای `k=1`). دو رفع ریشه‌ای (سهم‌های مجازی OZ و سهم‌های قفل‌شده اولیه/dead shares) در مدل **کاملاً غیرسودمند** می‌شوند (سود مهاجم ≤ ۱- lamport در همه نقاط).
5. **عملیاتی‌سازی در عمل**: حمله کامل «سهم صفر» فقط برای مهاجمِ **تنها-LP (تقریباً مالک ۱۰۰٪ سهم‌ها)** سودمند است؛ در استخر بالغ با LPهای دیگر، donation به دیگران نشت می‌کند (مدل: مالکیت ۵۰٪ → زیان ~۵۰ SOL در برابر سرقت ۰.۰۰۰۱ SOL). بنابراین برای استخر اصلی Marinade روی Mainnet (بالغ از ۲۰۲۱) عملاً غیرقابل‌بهره‌برداری است، اما برای **هر استخر تازه/کوچک/تازه‌ساخته (شامل deploymentهای جدید، forkها و استخرهای مشتق از همین کد)** کاملاً عملی است — دقیقاً همان الگوی معروف first-depositor در DeFi. همچنین ناقضِ invariant مستندشده در `Docs/Backend-Design.md` («ارزش LP هرگز کاهش نمی‌یابد») است.
6. **محدودیت محیط (دلیل BLOCKED)**: در این sandbox هیچ `cargo`/`rustc`/`solana-test-validator`/`anchor` وجود ندارد؛ `crates.io`، `static.rust-lang.org` و `release-assets.githubusercontent.com` (محل دانلود assetهای release) همگی شبکه-مسدود هستند؛ بنابراین نه ابزار SBF قابل نصب است و نه حتی یک باینری `solana-test-validator` قابل دانلود — و از آنجا که `marinade_finance.so` برای کامیت هدف در هیچ release/CI artifact موجود نیست، **ساخت/استقرار برنامه هدف ناممکن است**. طبق قانون صداقت، «اعتبارسنجی اجرایی» متوقف و وضعیت `BLOCKED — ENVIRONMENT / TOOLCHAIN` گزارش شد. تلاش‌ها و خروجی‌های واقعی در بخش‌های ۵–۷ آمده است.

---

## ۲. ارجاع دقیق سورس (Source References)

همه شماره‌ها برای کامیت `5948b2f5` هستند.

| # | مفهوم | مکان دقیق |
|---|-------|-----------|
| S1 | مقداردهی اولیه `lp_supply = 0` | `programs/marinade-finance/src/instructions/admin/initialize.rs:281` |
| S2 | مقداردهی اولیه `liquidity_sol_cap = u64::MAX` | `initialize.rs:283` |
| S3 | `min_deposit = 1` (config ورودی admin) | `initialize.rs:183` |
| S4 | `min_withdraw = 1` (config ورودی admin) | `initialize.rs:184` |
| S5 | محاسبه `rent_exempt_for_token_acc = rent.minimum_balance(Account::LEN=165)` = ۲٬۰۳۹٬۲۸۰ lamport و شرط `check_sol_leg` که sol leg باید **دقیقاً** با همین مبلغ از قبل شارژ شده باشد | `initialize.rs:144, 159, 239-243` |
| S6 | `liq_pool_sol_leg_pda: SystemAccount` — یعنی تحت مالکیت System Program و **هرکس می‌تواند مستقیم SOL واریز کند** | `instructions/liq_pool/add_liquidity.rs:44` |
| S7 | `require_gte!(lamports, min_deposit)` تنها گارد ورود | `add_liquidity.rs:66-71` |
| S8 | فراخوانی `check_liquidity_cap(lamports, sol_leg.lamports())` | `add_liquidity.rs:81` |
| S9 | همگام‌سازی `lp_supply = lp_mint.supply` اگر `supply > lp_supply` | `add_liquidity.rs:85-92` |
| S10 | `sol_leg_available_balance = sol_leg_balance − rent_exempt_for_token_acc` (کم‌کردن R) | `add_liquidity.rs:103` |
| S11 | `total_liq_pool_value = sol_leg_available + msol_leg_value` | `add_liquidity.rs:104-105` |
| S12 | `shares_for_user = shares_from_value(lamports, total_liq_pool_value, lp_supply)` — **بدون بررسی ≥1** | `add_liquidity.rs:114` |
| S13 | `mint_to(shares_for_user)` — mint حتی برای صفر | `add_liquidity.rs:133-147` |
| S14 | `proportional` با تقسیم کف روی u128 و `denominator==0 → Ok(amount)` | `calc.rs:11-18` |
| S15 | `shares_from_value`: اگر `total_shares==0` مقدار ورودی؛ غیر از آن `floor(value·S/T)` | `calc.rs:24-31` |
| S16 | `check_liquidity_cap`: `require_lte!(sol_leg_balance + transfering_lamports, liquidity_sol_cap)` — فقط در `add_liquidity` | `state/liq_pool.rs:87-97` |
| S17 | خروج: `sol_out = proportional(tokens, sol_leg−R, lp_supply)`، `msol_out = proportional(tokens, msol_leg, lp_supply)` | `instructions/liq_pool/remove_liquidity.rs:92-100` |
| S18 | گارد `min_withdraw` روی `sol_out + msol_to_sol(msol_out)` | `remove_liquidity.rs:104-105` |
| S19 | `MAX_WITHDRAW_ATOM = 0.1 SOL` **فقط** سقفِ تنظیم `min_withdraw` توسط admin است (`require_lte!(min_withdraw, MAX_WITHDRAW_ATOM, MinWithdrawIsTooHigh)`) — **هیچ محدودیت تک‌پایه‌ای در `remove_liquidity` وجود ندارد** | `state/mod.rs:114` + `instructions/admin/config_marinade.rs:122-127` (و نه `remove_liquidity.rs`) |
| S20 | همگام‌سازی نامتقارن `lp_supply` در خروج (کمینه‌سازی؛ کامنت داخلی "bug found") | `remove_liquidity.rs:81-88` |
| S21 | `msol_to_sol = value_from_shares(amount, total_virtual_staked, msol_supply)` | `state/mod.rs:252-259` |
| S22 | ممنوعیت `lp_mint.supply == 0` در `deposit` (ولی نه در add/remove Liquidity) | `instructions/deposit.rs:157-161` |
| S23 | `mint_to` در anchor-spl: CPI wrapper بدون بررسی مقدار | `anchor-spl v0.31.1 `spl/src/token.rs:59-77` (سورس رسمی coral-xyz/anchor tag v0.31.1) |
| S24 | `spl_token::instruction::mint_to` بدون شرط `amount>0` | `spl-token v7.0.0 `program/src/instruction.rs:1087-1114` |
| S25 | **`if amount == 0 { ... }` — صفر مجاز است** (فقط بررسی owner حساب‌ها) | `spl-token v7.0.0 `program/src/processor.rs:562-565` |
| S26 | `overflow-checks = true` در profileهای dev/release | `programs/marinade-finance/Cargo.toml` |
| S27 | invariant مستند: «LP price monotonic / SOL value never decreases» | `Docs/Backend-Design.md` |
| S28 | مقدار `R` در فاز ۱ مستند شد: `LEGACY_MIN_BALANCE = 2_282_880`؛ `rent.minimum_balance(165)` = ۲٬۰۳۹٬۲۸۰ (S5) | `initialize.rs` + `state/mod.rs:306-309` |

> نسخه‌های resolved از `Cargo.lock` خود پروژه: `spl-token = 7.0.0`، `anchor-spl = 0.31.1`، `solana-program = 2.3.0` — سورس `spl-token v7.0.0` و `anchor v0.31.1` از مخازن رسمی (GitHub) دریافت و خط‌به‌خط تطبیق داده شد.

---

## ۳. بازسازی دقیق مدل حسابداری و استنتاج ریاضی (بدون تقریب)

### ۳-۱. معادلات حاکم (عینِ semantics کد)

- **قیمت سهم**: با `S = lp_supply` (مجازی، ولی همگام‌شده با `lp_mint.supply`) و `T = total_liq_pool_value`:
  - سهم صادرشده برای سپرده `v`: `k(v) = shares_from_value(v, T, S)`:
    - اگر `S = 0`: `k = v` (نرخ ۱:۱ عینی — `calc.rs:25-27`)
    - وگرنه: `k = ⌊v·S / T⌋` (تقسیم کف روی u128؛ `calc.rs:15`، `add_liquidity.rs:114`)
  - ارزش بازخرید سهم `t`: `sol_out = ⌊t·(sol_leg − R) / S⌋` و `msol_out = ⌊t·msol_leg / S⌋` (`remove_liquidity.rs:92-100`)
- **تعریف T**: `T = (sol_leg − R) + msol_to_sol(msol_leg)` (`add_liquidity.rs:103-105`)؛ یعنی `R` (کف rent حساب توکن) از ارزش **کسر** می‌شود ولی موجودی واقعی `sol_leg` آن را شامل است.
- **msol_to_sol**: `= ⌊msol_amount · total_virtual_staked / msol_supply⌋` (`state/mod.rs:252-259`)؛ با `msol_supply == 0` شاخه `denominator==0` برمی‌گرداند `amount` (`calc.rs:12-13`).
- **همگام‌سازی `lp_supply`**:
  - در `add_liquidity`: اگر `lp_mint.supply > lp_supply` → `lp_supply = lp_mint.supply` (`add_liquidity.rs:85-92`)
  - در `remove_liquidity`: فقط اگر `lp_mint.supply ≤ lp_supply` → `lp_supply = lp_mint.supply` (`remove_liquidity.rs:81-88`)؛ حالت `supply > virtual` عمداً به‌روز نمی‌شود (کامنت داخلی "bug found") — انحراف جزئی در مخرج برای بازخرید، در جهت محافظه‌کارانه.
- **سقف نقدینگی (`liquidity_sol_cap`)**: فقط در `add_liquidity`: `sol_leg_balance + lamports ≤ liquidity_sol_cap` (`liq_pool.rs:87-97`). **دونیت‌ها (انتقال System) و `deposit` (که واریزی را به پای SOL تبدیل می‌کند — `deposit.rs:136-140`) از این گارد عبور می‌کنند**.
- **min_deposit / min_withdraw**: `min_deposit` فقط روی مبلغ ورودی است (`add_liquidity.rs:70`) — نه روی سهم خروجی؛ `min_withdraw` روی `sol_out + msol_to_sol(msol_out)` (`remove_liquidity.rs:103-107`) اعمال می‌شود. **نکته اصلاحی مهم**: `MAX_WITHDRAW_ATOM = 0.1 SOL` (S19) هیچ محدودیتی بر خروج ندارد — فقط سقفِ تنظیمِ admin برای `min_withdraw` است؛ یعنی خروج‌ها هیچ حداقل تک‌پایه‌ای ندارند و حمله حتی در مقیاس ۱ lamport هم اجرا می‌شود (مدل: `A=1, D=1, v=1 → profit=1`).
- **تقسیم کف و سرریز**: تمام ضرب‌ها در u128 و تقسیم کف؛ `u64::try_from` → `CalculationFailure` هنگام سرریز (`calc.rs:15-16`)؛ جمع‌های u64 در `check_liquidity_cap` با `overflow-checks=true` (پروفایل release) هنگام سرریز panic می‌کنند (S26).

### ۳-۲. اثبات دقیق حمله «سهم صفر» (first-depositor)

حالت تازه (پس از `initialize`): `S=0`، `T=0`، `sol_leg=R`، `min_deposit=1`، `cap=u64::MAX` (S1–S5).

1. مهاجم سپرده `A=1`: چون `S=0` → `k_A = A = 1` (۱:۱). اکنون `S=1`، `T=A=1`.
2. مهاجم donation مستقیم `D` (انتقال System به `liq_sol` PDA — ممکن طبق S6): اکنون `sol_leg = R+A+D`، `T = A+D`.
3. قربانی سپرده `v`: `k_V = ⌊v·S / T⌋ = ⌊v·A/(A+D)⌋`.
   - **شرط سهم صفر**: `k_V = 0 ⟺ v·A < A+D ⟺ D > A(v−1)`. برای `A=1`: **`D ≥ v`** (حداقل یک lamport کمتر از v کافی نیست: `D=v−1 → k_V=1`).
   - تراکنش قربانی **موفق** است (هیچ بررسی مانع نیست — S7 فقط مبلغ را چک می‌کند؛ `mint_to(0)` مجاز است — S23–S25). مبلغ `v` کاملاً به `sol_leg` می‌رود و **هیچ سهمی به قربانی داده نمی‌شود**.
4. مهاجم `remove_liquidity(1)`:
   - `sol_out = ⌊1·(R+A+D+v−R)/1⌋ = A+D+v`، `msol_out = 0` (S17)
   - تنها گارد خروج، `min_withdraw` روی مجموع (`remove_liquidity.rs:103-107`) است — برای `A+D+v ≥ 1` (پیش‌فرض `min_withdraw=1`) همیشه پاس می‌شود؛ **هیچ حداقل تک‌پایه‌ای وجود ندارد** (S19 اصلاح‌شده) — پس حمله در هر مقیاسی از `v ≥ 1` lamport ممکن است.
   - **سود خالص مهاجم = `(A+D+v) − (A+D) = v`**؛ یعنی دقیقاً کل سپرده قربانی. donation کاملاً بازگردانده شد — هزینه واقعی = فقط کارمزد تراکنش (~۵٬۰۰۰ lamport).

**نتیجه ریاضی**: برای هر `v` دلخواه، با `A=1` و `D=v`، زیان قربانی = سود مهاجم = `v` با صفر انحراف (بدون هیچ تقریب). این نتیجه در خروجی مدل نیز عیناً تکرار شد (بخش ۷، TEST A–D).

### ۳-۳. سرقت جزئی (زیر آستانه سهم صفر)

حتی وقتی `k_V ≥ 1`، کف‌کردن می‌تواند بخشی از سپرده را به دارندگان سهم موجود برساند. برای `A=S=1` و `k_V=1`: زیان قربانی = `v − ⌊(T+v)/2⌋` که در `D ≈ v/2` به **~۲۵٪ سپرده** می‌رسد (مدل: `D=5e9, v=1e10 → loss=2,499,999,999`). bound کلی (اثبات‌شده تحلیلی + فاز مدل): برای `k_V=1` و `T → vS/2⁺`، زیان به **`v/2`** نزدیک می‌شود (فاز: ۴۹.۹۷٪ در `S=133914`) — یعنی سرقت جزئی می‌تواند تا **نیمی** از سپرده قربانی باشد. این سرقت جزئی حتی توسط رفعِ «حداقل یک سهم» هم مسدود **نمی‌شود** (بخش ۱۱).

### ۳-۴. اثر donation روی بقیه سیستم

- `T` بادکرده مستقیماً وارد `liq_pool_value = msol_to_sol(lp_supply)` (`state/mod.rs:252-259`) می‌شود → در `update` قیمت LP محاسبه‌شده (`update.rs:350-357`) را می‌پراند و پایه `liq-pool fee` در `deposit` (`deposit.rs:144-151`) را تغییر می‌دهد. در نتیجه donation یک **dust attack غیرمستقیم روی fee تبدیل SOL→mSOL** نیز هست (که در گزارش فاز ۱ به‌صورت MSA-02/حرف‌های جانبی دیده شد).
- هیچ مکانیزمِ پس‌دادن donation وجود ندارد: donation فقط از طریق بازخرید سهم (remove_liquidity) قابل برداشت است — یعنی هر مقدار donation، ارزش همه سهم‌ها را بالا می‌برد (اساس حمله).

---

## ۴. پیش‌نیازهای حمله (Preconditions) — بررسی A / B / C

### A. استخر تازه (fresh pool)
- وضعیت اولیه واقعی پس از `initialize`: `lp_supply=0` (S1)، `lp_mint.supply=0`، `sol_leg=R=2,039,280` (S5)، `min_deposit=1` (S3)، `min_withdraw=1` (S4)، `liquidity_sol_cap=u64::MAX` (S2)، `msol_leg=0`.
- اولین سپرده حتی ۱ lamport: مجاز (`min_deposit=1`) و ۱:۱ سهم می‌گیرد. **«اولین سپرده‌گذارِ تنها» لازم نیست — کافی است مهاجم عملاً تنها (یا غالب‌ترین) دارنده سهم باشد**؛ در استخر تازه با `A=1` این برقرار است.
- **مقیاس حمله**: چون `remove_liquidity` هیچ حداقل تک‌پایه‌ای ندارد (S19)، حمله در هر مقیاسی از `v ≥ 1` lamport اجرا می‌شود (مدل: `A=1,D=1,v=1 → profit=1`)؛ برخلاف تصور رایج، حداقل ۰.۱ SOL لازم نیست.
- نکته جانبی (مدل): اگر **قبل** از اولین سپرده donation شود، اولین سپرده‌گذار آن donation را می‌برد (`shares_from_value` وقتی `S=0` مقدار T را نادیده می‌گیرد) — مدل: `add(1)` بعد از `donate(12345) → shares=1` و کل ۱۲۳۴۵ مال او می‌شود. این «donation grab» معصومانه نیست ولی برای مهاجم اول، حمله اصلی (بند ۳-۲) قدرتمندتر است.

### B. استخر موجود (existing pool)
- آستانه عمومی سهم صفر: `k_V = 0 ⟺ D > v·S − T` (با فرض `S≥1`). یعنی donation لازم با ارزش فعلی استخر (`T`) کاهش می‌یابد و با `S` زیاد می‌شود.
- **اثر پای mSOL**: چون `T` شامل `msol_to_sol(msol_leg)` است (S11)، وجود mSOL در پا، donation لازم را به همان اندازه کم می‌کند. مدل (TEST F): استخر با `S=10^6` و `msol_leg=5·10^5` (قیمت ۱): به‌جای `D ≥ 10^11`، فقط `D ≥ v·S − T + 1 = 99,998,500,001` لازم است و مهاجم پای mSOL را نیز با خود می‌برد (`msol_out = 500,000`) — سود حمله = `v` (به‌علاوه ارزش mSOL از قبل متعلق به خودش).
- **اما برای مهاجمِ نه‌تنها**: اگر سهم مهاجم `f<1` باشد، donation به نسبت `(1−f)` به دیگران نشت می‌کند و حمله زیان‌ده می‌شود. مدل: مالکیت ۵۰٪ با `D≈10^11` → **سود مهاجم = −۴۹,۹۹۹,۴۵۰,۰۰۱ lamport**. بنابراین پیش‌نیاز عملی واقعی: **مهاجم باید ≈۱۰۰٪ سهم‌ها را داشته باشد (استخر تازه یا خیلی کوچک/غیرفعال)**.
- مرز قطعی سهم صفر (مدل، `A=1, v=100`): `D=99 → k_V=1`؛ `D=100 → k_V=0` — دقیقاً همان `D ≥ v`.

### C. دونیت مستقیم (direct donation)
- مقصد: `liq_pool_sol_leg_pda` — حسابی **System-owned** (S6)؛ بنابراین یک `SystemProgram.transfer` معمولی از هر کیف پولی پذیرفته می‌شود. هیچ محدودیت پنهانی وجود ندارد (نه امضای خاصی، نه گاردی).
- آیا لحاظ می‌شود؟ بله — اما نه به‌صورت state-tracked؛ صرفاً از موجودی زنده حساب خوانده می‌شود (`add_liquidity.rs:103`) و در T لحاظ می‌شود. مدل (TEST B): `sol_leg` قبل/بعد donation دقیقاً `+D`.
- آیا با `remove_liquidity` قابل برداشت است؟ فقط از طریق بازخرید سهم؛ یعنی به نسبت سهم‌های موجود بین همه LPها تقسیم می‌شود — همان خاصیتی که حمله را ممکن می‌کند.

---

## ۵. راه‌اندازی Local Validator (Local Validator Test Setup) — وضعیت تلاش‌ها

هدف: اجرای TEST A–F روی `solana-test-validator` محلی با `marinade_finance.so` ساخته‌شده از **عیناً کامیت `5948b2f5`**. نتیجه: **ناممکن در این محیط**. شرح دقیق:

1. **ابزار زنجیره‌ای Rust/Solana وجود ندارد**: `which cargo rustc solana anchor solana-test-validator cargo-build-sbf` → همه ناموجود؛ جست‌وجوی کامل فایل‌سیستم (`find / -name cargo -type f` با عمق بالا) → هیچ نتیجه‌ای. Node v22.22.3 و Python 3 موجودند ولی جایگزین Rust نیستند.
2. **شبکه مخازن بسته است** (خروجی‌های واقعی در بخش ۷):
   - `https://index.crates.io/config.json` و `https://static.crates.io/` → اتصال ناموفق (`000FAIL`) — یعنی **دانلود ۲۷۰ بسته Cargo.lock ناممکن**.
   - `https://static.rust-lang.org/dist/channel-rust-stable.toml` → ناموفق — نصب rustup ناممکن.
   - `https://github.com/.../releases/download/...` → `302` به `release-assets.githubusercontent.com` و سپس **`OpenSSL SSL_connect: SSL_ERROR_SYSCALL`** — یعنی **هیچ binary قابل دانلودی از GitHub Releases** (solana-release شامل `solana-test-validator`، rustup-init، platform-tools) در دسترس نیست.
   - `apt-get -s install rustc cargo` → `E: Unable to locate package` — مخزن apt هم بسته/خالی.
3. **باینری از پیش‌ساخته‌ای برای کامیت هدف وجود ندارد**: `gh api repos/{marinade-finance,o0o0okay}/liquid-staking-program/actions/artifacts` → هیچ artifact؛ `.../releases` → خالی. یعنی حتی اگر validator هم بود، `marinade_finance.so` برای `5948b2f5` قابل تهیه نبود.
4. **نتیجه‌گیری طبق قواعد صداقت**: از آنجا که ابزار موردنیاز (toolchain سازگار با Anchor 0.31.1 / Solana 2.3.13) در دسترس نیست، **اعتبارسنجی اجرایی on-chain متوقف شد** و هیچ‌گونه ادعایی مبنی بر اجرای تست یا موفقیت تراکنش وجود ندارد. مدل Python در بخش ۷ صرفاً **شبیه‌سازی حساب صحیح دقیق** است (نه تست Anchor) و فایل تست TypeScript (`audit/poc-msa01/msa01_poc.ts`) برای Phase 3 نوشته شده ولی **اجرا نشده است**.

---

## ۶. دستورات واقعی اجراشده (Actual Test Commands)

```bash
# 1) جست‌وجوی ابزار
which cargo rustc solana anchor solana-test-validator cargo-build-sbf
find / -maxdepth 6 \( -name cargo -o -name rustc -o -name solana-test-validator \) -type f 2>/dev/null

# 2) آزمون شبکه مخازن
for u in https://index.crates.io/config.json https://static.crates.io/ \
         https://static.rust-lang.org/dist/channel-rust-stable.toml \
         https://solana-tools.s3.amazonaws.com/; do
  curl -sI --max-time 6 -o /dev/null -w "%{http_code}" "$u"; done
# -> 000FAIL (هر چهار مورد)

# 3) دانلود binary از GitHub Releases (solana-release شامل test-validator)
curl -L --max-time 60 -o /tmp/probe2.bin \
  https://github.com/anza-xyz/agave/releases/download/v2.3.13/agave-install-init-x86_64-unknown-linux-gnu
# -> curl: (35) OpenSSL SSL_connect: SSL_ERROR_SYSCALL in connection to
#          release-assets.githubusercontent.com:443

# 4) apt
apt-get -s install rustc cargo
# -> E: Unable to locate package rustc / cargo

# 5) جست‌وجوی باینری/آرتیفکت آماده پروژه
gh api repos/marinade-finance/liquid-staking-program/actions/artifacts   # -> خالی
gh api repos/o0o0okay/liquid-staking-program/actions/artifacts          # -> خالی
gh api repos/marinade-finance/liquid-staking-program/releases          # -> خالی

# 6) مدل حسابداری دقیق (شبیه‌سازی — نه تست on-chain)
python3 audit/poc-msa01/msa01_model.py > audit/poc-msa01/model_outputs.txt
# -> exit=0 — خروجی کامل در بخش ۷ و فایل model_outputs.txt
```

> تست‌های Anchor (`anchor test`) **اجرا نشدند**. فایل `audit/poc-msa01/msa01_poc.ts` (TEST A–F) برای اجرا در محیط دارای toolchain آماده است.

---

## ۷. خروجی‌های واقعی (Actual Test Outputs)

### ۷-۱. خروجی واقعی مدل (`python3 audit/poc-msa01/msa01_model.py`)

> برچسب: **MODEL — شبیه‌سازی حساب صحیح دقیق** (transcription عینِ `calc.rs`/`add_liquidity.rs`/`remove_liquidity.rs` با کفِ تقسیم u128 و محدوده u64). این‌ها خروجی‌های واقعیِ اجرای همان اسکریپت‌اند، اما **تست روی زنجیره نیستند**.

**TEST A–D (استخر تازه، `A=1`، `D=v=10 SOL`، قربانی `v=10 SOL`)** — چکیده:

```
A_attacker_shares: 1                          # سپرده 1 lamport -> 1 سهم (1:1)
B_sol_leg_before: 2039281   B_sol_leg_after: 10002039281   B_donation: 10000000000
C_status: SUCCESS   C_victim_shares: 0        # تراکنش قربانی موفق، صفر سهم!
D_attacker_sol_out: 20000000001               # A+D+v کامل
D_attacker_invested: 10000000001
D_attacker_profit: 10000000000                # = v دقیقاً
D_victim_loss: 10000000000                    # = v دقیقاً
victim loss    : 10000000000 lamports (10.000000000 SOL)
attacker profit: 10000000000 lamports (10.000000000 SOL)
```

**آستانه دقیق (A=1, v=100)**: `D=97→k=1 (loss=1)`؛ `D=98,99→k=1 (loss=0)`؛ `D=100→k=0 (loss=100)`؛ `D=101→k=0`. یعنی **`D ≥ v`**.

**سرقت جزئی (v=10 SOL)**: `D=5 SOL→k=1, loss=2,499,999,999 (≈25%)`؛ `D=9,999,999,998→loss=0`؛ `D=10 SOL→k=0, loss=10 SOL`.

**اقتصاد مهاجم — donation بازپس‌داده می‌شود**:

```
D=10000000000: gets back 20000000001, invested 10000000001, PROFIT=10000000000 (= v)
D=20000000000: gets back 30000000001, invested 20000000001, PROFIT=10000000000 (= v)
D=50000000000: gets back 60000000001, invested 50000000001, PROFIT=10000000000 (= v)
```

**آستانه سهم صفر برای `S` بزرگ (قربانی ۱ SOL)**: حداقل donation برابر `v·S − T + 1` — برای `S=10^6` حدود `10^15` lamport (هزار SOL)؛ برای `S=10^14` حدود `10^23` lamport که **فراتر از u64 و فراتر از کل عرضه SOL** است (مدل با Overflow ناممکن بودن آن را نشان داد) — یعنی استخرهای بزرگ عملاً مصون‌اند.

**TEST E — مرز دقیق ردِّ cap (`v=D=10^9, A=1`، مرز = `R+1+D+v = 2,002,039,281`)**:

```
C=2002039282: victim SUCCESS
C=2002039281: victim SUCCESS                  # شرط ≤ برقرار
C=2002039280: victim FAILED: LiquidityIsCapped(1002039281+1000000000>2002039280)
```

**TEST F — پای mSOL غیرصفر (`S=10^6, msol_leg=5·10^5, v=10^5`)**:

```
zero-share needs D >= v*S - T + 1 = 99998500001      # donation با T کم شد
attacker: sol_out=99999600001 msol_out=500000        # پای mSOL را هم برد
victim shares=0  victim_loss=100000  attacker_profit=600000   # = v + ارزش mSOLِ خودش
```

**مالکیت ۵۰٪ (استخر موجود)**: `victim shares=0, victim_loss=100000, attacker_profit=-49999450001` — حمله زیان‌ده.

**مرزهای تکمیلی (اجرای دوم مدل — property/boundary)**:

```
TINY-SCALE: A=1, D=1, v=1 -> k_v=0, victim_loss=1, attacker_profit=1    # حمله در مقیاس 1 lamport
min_withdraw=5: withdraw sum=1 -> WithdrawAmountIsTooLow(1)؛ sum=5 -> OK (مرز شاملِ >=)
OVERFLOW EDGE: v=1e10, S=1e18, T=1 -> CalculationFailure               # سپرده revert می‌شود (DoS لبه‌ای)
FUZZ (seeded, 199147 حالت با k>=1):
  بدترین کسر زیان قربانی (k>=1، مهاجم تک-LP) = 49.9723%
  worst case (S,v,D,k,loss,profit) = (133914, 14456, 968435444, 1, 7224, 7223)
  bound تحلیلی: loss < v/2 برای k=1 در T2 -> vS/2+   (رفع R1 این را نمی‌بندد)
```

**رفع‌ها (چکیده — بخش ۱۱ کامل)**:

```
R1 (require shares>=1): worst profit = 24/100 lamport در D=50 (S=1)؛ اما bound کلی سرقت جزئی = ~50% (فاز) -> ناکافی
R2 (OZ virtual offset=10^6): در همه Dها profit ≤ -1؛ زیان قربانی ≤ 1 lamport؛ round-trip عادی = 1 lamport ضرر
R3 (dead shares): dead ∈ {1,2,10,1000} → worst profit = -1 (هرگز سودمند نیست)
```

### ۷-۲. خروجی‌های واقعی محیط (خلاصه)

- `which cargo rustc solana anchor ...` → همه ناموجود (فقط `python3`, `node`, `gh`).
- `curl` probes → `000FAIL` برای index.crates.io/static.crates.io/static.rust-lang.org.
- دانلود GitHub Release → `curl: (35) ... SSL_ERROR_SYSCALL ... release-assets.githubusercontent.com`.
- `apt-get -s install rustc cargo` → `E: Unable to locate package`.
- `gh api .../actions/artifacts` و `.../releases` → خالی.

---

## ۸. محاسبات مالی: زیان قربانی و سود مهاجم (Victim Loss / Attacker Profit)

سناریوی پایه (مدل و ریاضی یکی‌اند):

| سناریو | سپرده قربانی (v) | donation (D) | سهم قربانی | زیان قربانی | سود خالص مهاجم |
|--------|------------------|--------------|-----------|-------------|----------------|
| تازه، A=1، D=v | 10 SOL | 10 SOL | **0** | **10 SOL** | **10 SOL** (donation بازگشتی؛ هزینه = ~0.00001 SOL کارمزد) |
| تازه، A=1، D=v−1 | 10 SOL | 10−ε | 1 | 0 | 0 |
| تازه، A=1، D=v/2 | 10 SOL | 5 SOL | 1 | **2.5 SOL (25%)** | 2.5 SOL |
| تازه، A=1، D=2v و 5v | 10 SOL | 20/50 SOL | 0 | 10 SOL | 10 SOL (donation کامل بازمی‌گردد) |
| موجود، مهاجم ۵۰٪، D≈100k SOL | 0.0001 SOL | ~100k SOL | 0 | 0.0001 SOL | **−49,999 SOL** (زیان‌ده) |
| موجود با پای mSOL، مهاجم ~تنها-LP | 0.1 SOL | ~100k SOL | 0 | 0.1 SOL | ~0.1 SOL (+ mSOL خودش) |

**جمع‌بندی مالی**: در حالت تازه/تنها-LP، سود مهاجم دقیقاً `v` (۱۰۰٪ سپرده قربانی) با هزینه واقعی نزدیک صفر است؛ در استخرهای دارای LP واقعی، حمله سهم-صفر زیان‌ده است و فقط سرقت Rounding جزئی (حداکثر ~۲۵٪ برای S=1، و مقادیر کوچک‌تر برای S بزرگ‌تر) باقی می‌ماند.

---

## ۹. تحلیل اجباری `check_liquidity_cap` (Liquidity Cap Analysis)

تعریف (S16): در `add_liquidity` فقط:

```
require:  sol_leg_balance + lamports ≤ liquidity_sol_cap     (liq_pool.rs:93)
```

نکات ساختاری:

1. **دونیت‌ها از cap عبور می‌کنند**: انتقال System به `liq_sol` هیچ hook برنامه‌ای ندارد؛ بنابراین cap فقط ورودی‌های رسمی `add_liquidity` را می‌بندد — نه donation را، نه تبدیل `deposit` به پای SOL را (`deposit.rs:136-140`).
2. **cap با T متفاوت است**: cap موجودی **خام** (شامل R) را می‌سنجد در حالی که ارزش سهم، `R` را کسر می‌کند. یعنی کف مؤثر cap برای سپرده‌ها `C − R` است.
3. **بازه دقیق donation برای حمله سهم-صفر با موفقیت قربانی** (تازه، A=1):

```
D_min = v                    (شرط سهم صفر: D ≥ v)
D_max = C − R − A − v        (شرط موفقیت تراکنش قربانی: (R+1+D) + v ≤ C)
بازه غیرخالی  ⟺  v ≤ C − R − 1 − v  ⟺  C ≥ R + 2v + 1
```

4. **با پیکربندی پیش‌فرض (`C = u64::MAX`)**: بازه همیشه غیرخالی و عملاً نامحدود — **حمله کاملاً ممکن است**.
5. **با C تنظیم‌شده**: برای `v=10 SOL` و `A=1`: بازه `[10 SOL, C − R − 10 SOL]` — برای هر `C ≥ ~20 SOL` غیرخالی. مدل دقیقاً مرز رد را نشان داد: `C = 2,002,039,281` (برای v=D=1 SOL) موفق، `C−1` رد با `LiquidityIsCapped`.
6. **حداکثر donation قبل از ردِّ قربانی**: `D_max = C − R − A − v`. حداکثر مبلغ قابل سرقت در یک تراکنش قربانی = `min(v, C − R − A − D)` — یعنی با cap پایین‌تر از `R+2v`، حمله سهم-صفر یک‌ضربه‌ای ناممکن می‌شود (هرچند سرقت Rounding جزئی هنوز ممکن است).

**نتیجه cap**: گارد فعلی (حتی وقتی admin آن را تنظیم کند) مانع حمله نیست مگر آنکه `C < R + 2v` برای اندازه‌های سپرده واقعی باشد — که خودش باعث قطع سرویس سپرده‌های بزرگ می‌شود؛ یعنی cap ابزار حفاظتی مناسبی در برابر MSA-01 نیست.

---

## ۱۰. تحلیل False Positive — چرا ممکن است عملاً کار نکند؟

با وجود اثبات ریاضی، ملاحظات جدی عملی:

1. **پیش‌نیاز «تنها-LP بودن»**: در استخر بالغ (مانند liq-pool فعلی Marinade روی Mainnet از ۲۰۲۱ با LPهای متعدد)، مهاجم نمی‌تواند donation را پس بگیرد؛ نشت به دیگران حمله را زیان‌ده می‌کند (مدل: −۵۰ SOL زیان در مالکیت ۵۰٪). بنابراین روی استخر اصلیِ فعلی، حمله «کامل» عملاً غیرقابل‌بهره‌برداری است.
2. **بزرگی `S` و `T`**: برای استخرهای بزرگ، donation لازم برای سهم-صفر به `v·S − T` می‌رسد که برای `S`های واقعی بزرگ (مثلاً ۱۰^۱۴) فراتر از کل عرضه SOL است (مدل).
3. **زمان‌بندی**: مهاجم باید دقیقاً بعد از donation و قبل از سپرده قربانی عمل کند (الگوی sandwich روی Solana با Jito bundle عملی است، ولی هزینه عملیاتی دارد).
4. **چرا با این حال FP نیست**: (الف) کد، هیچ مانعی برای `mint_to(0)` ندارد — مسیر در **هر deployment تازه از همین کد** (شامل استخرهای کوچک/جدید/فورک‌ها و تست‌نت‌های خصوصی) زنده است؛ (ب) سرقت جزئی Rounding (تا ~۲۵٪ حتی برای S=1 و مقادیر کوچک برای S بزرگ‌تر) حتی بدون سهم-صفر ممکن است و توسط هیچ گاردی بسته نشده؛ (ج) نقض مستقیم invariant مستند `Docs/Backend-Design.md` (مونوتونیک بودن قیمت LP) است؛ (د) کلاس این باگ (first-depositor inflation) در DeFi کلاسیک و پذیرفته‌شده است و در Immunefi «سرقت مستقیم وجوه کاربر» محسوب می‌شود.
5. **نتیجه تحلیل FP**: این مورد **FP نیست**؛ اما شدت عملیاتی آن به بلوغ/اندازه استخر بستگی دارد (بخش ۱۲).

---

## ۱۱. مقایسه رفع‌های پیشنهادی (Remediation Comparison)

هر سه رفع روی مدل (حساب دقیق) آزمایش شدند:

### R1. `require_gte!(shares_for_user, 1)` در `add_liquidity`
- **حمله سهم-صفر را می‌بندد؟** بله — تراکنش قربانی با خطا برمی‌گردد و سپرده‌اش در امان می‌ماند (مدل: `D=v → 'R1 min-shares: victim tx reverts - SAFE'`).
- **ناکافی**: سرقت جزئی Rounding باقی می‌ماند — مدل: بدترین حالت در `S=1`: زیان قربانی **۲۴ از ۱۰۰ (۲۴٪)** در `D=50`؛ و **bound کلی ~۵۰٪** (فاز ۲۰۰هزارحالتی: ۴۹.۹۷٪ در `S=133914, k=1`؛ اثبات تحلیلی: `loss < v/2`). یعنی برای `S` بزرگ‌تر نه‌تنها کم نمی‌شود بلکه به نصف نزدیک‌تر می‌شود.
- سپرده‌های عادی: سالم؛ برداشت‌ها: سالم؛ سازگاری با state موجود: عالی (تک‌خط). **توصیه: به‌عنوان لایه تدافعی، نه رفع ریشه‌ای**.

### R2. آفست سهم/دارایی مجازی (الگوی OpenZeppelin ERC-4626)
- **فرمول مشتق‌شده** (با `O = 10^offset`، مثلاً `10^6`):
  - سپرده: `k = ⌊v·(S+O) / (T+1)⌋`
  - بازخرید: `out = ⌊t·(T+1) / (S+O)⌋`
  - (برای استخر دوپایه: همین فرمول روی ارزش کل اعمال شود؛ خروجی بین دو پایه به نسبت `proportional` تقسیم شود.)
- **حمله را می‌بندد؟** بله — در اسکن مدل روی `D ∈ {0..10^9}`: **سود مهاجم همیشه ≤ ۱− lamport**؛ حتی در `D=10^9` که سهم صفر می‌شود، مهاجم ~میلیاردها lamport از دست می‌دهد.
- **معمولی‌ها سالم‌اند؟** بله — ضرر round-trip یک سپرده/برداشت عادی ۱ SOL = **۱ lamport** (مدل). زیان قربانی بی‌گناه ≤ ۱ lamport.
- سازگاری با state موجود: نیازی به migration ندارد (فرمول‌ها فقط عوض می‌شوند؛ offset ثابت است). اجرای دوپایه باید با دقت یکسان روی هر دو فرمول سپرده/برداشت اعمال شود.
- **نتیجه: رفع ریشه‌ایِ ترجیحی**.

### R3. سهم‌های قفل‌شده اولیه (MINIMUM_LIQUIDITY / dead shares)
- طراحی: در اولین سپرده، `d` سهم (مثلاً ۱۰۰۰ مثل Uniswap V2) به یک sink قفل‌شده (PDA بدون کلید خصوصی) mint شود؛ `S ≥ d` برای همیشه.
- **حمله را می‌بندد؟** بله — مدل: برای `d ∈ {1, 2, 10, 1000}` بدترین سود مهاجم در کل اسکن `D` برابر **۱− lamport** است؛ تلاش سهم-صفر با `D=v` حتی باعث می‌شود مهاجم نتواند خارج شود (`WithdrawAmountIsTooLow`) یا donation را ببازد. حتی مهاجم با موقعیت بزرگ (`A=10^6`) نیز **−۵۰۰,۳۳۴ lamport** زیان می‌کند.
- سپرده‌های عادی: اولین سپرده‌گذار `d` سهم کمتر می‌گیرد (هزینه جزئی و شفاف)؛ بقیه سالم.
- سازگاری: فقط اولین سپرده را تغییر می‌دهد؛ برای استخرهای موجودِ بزرگ (که ذاتاً مصون‌اند) مشکلی ایجاد نمی‌کند. **رفع ساده و ایمن**؛ توصیه ترکیبی: R1 + R3 یا R1 + R2.

### جمع‌بندی مقایسه

| معیار | R1 حداقل-سهم | R2 آفست مجازی (OZ) | R3 سهم قفل‌شده اولیه |
|------|--------------|-------------------|---------------------|
| حمله سهم-صفر | ✅ مسدود | ✅ مسدود (و زیان‌ده برای مهاجم) | ✅ مسدود (و زیان‌ده برای مهاجم) |
| سرقت Rounding جزئی | ❌ تا ~۵۰٪ باقی است (bound `v/2`) | ✅ ≤ ۱ lamport | ✅ غیرسودمند |
| سپرده/برداشت عادی | ✅ بدون تغییر | ✅ ضرر ≤ ۱ lamport | ✅ (هزینه کوچک اولین سپرده) |
| سازگاری با state موجود | ✅ تک‌خط | ✅ تغییر فرمول‌ها | ✅ فقط شرط اولین سپرده |
| پیچندگی اجرا | خیلی کم | متوسط (دقت دوپایه) | کم |

---

## ۱۲. توصیه شدت نهایی (Final Severity Recommendation)

- **طبقه‌بندی نهایی اعتبارسنجی**: `BLOCKED — ENVIRONMENT / TOOLCHAIN` (اجرای PoC زنجیره‌ای ممکن نشد؛ طبق قوانین، وضعیت CONFIRMED فقط با PoC اجرایی اعطا می‌شود).
- **ارزیابی سطح-کد/ریاضی**: مسیر حمله در کد **قطعی** است؛ اثبات ریاضی دقیق و مدل، هر ۵ شرط مالی CONFIRMED (موفقیت تراکنش قربانی، صفرسهمی، باقی‌ماندن وجه در استخر، برداشت وجه قربانی توسط مهاجم، سود خالص مثبت مهاجم) را **در سطح حسابداری** برآورده می‌کند. تنها حلقه باقی‌مانده، اجرای on-chain است.
- **شدت پیشنهادی (برای گزارش به Immunefi در صورت تأیید اجرایی در Phase 3)**:
  - **High** — «سرقت مستقیم وجوه کاربر» (سپرده قربانی) با پیش‌نیاز «استخر تازه/کوچک یا مهاجم غالب در سهم‌ها». معیار Critical ایمونفای (سرقت مستقیم وجوه) مصداق دارد، اما با توجه به اینکه استخر بالغ Mainnet عملاً مصون است، احتمالاً تیم/Immunefi آن را در سطح **High (یا Medium با تخفیف شرایط)** طبقه‌بندی می‌کنند. گزارش فاز ۱ آن را «Medium (High برای استخر خالی)» دانست؛ با تأیید مدل (بازگشت کامل donation و هزینه صفر حمله)، **توصیه به ارتقای رتبه به High** می‌شود.
  - مطابق scope ایمونفای (حذف: best-practice/اقتصادی/سیستمیک)، این مورد **در محدوده** است (سرقت وجوه کاربر) و PoC اجرایی الزامی است.

---

## ۱۳. عدم قطعیت‌های باقی‌مانده (Remaining Uncertainties)

1. **اجرای on-chain**: هیچ تست واقعی روی validator اجرا نشده است — `mint_to(0)` و donation هرچند از **سورس واقعی نسخه دقیق وابستگی‌ها** تأیید شدند (S23–S25)، اما رفتار runtime (مثلاً CPIها، rent، رفتار ATAها) باید در Phase 3 با PoC فایل `msa01_poc.ts` تأیید شود.
2. **وضعیت فعلی استخر Mainnet**: طبق محدودیت قانونی (بدون دسترسی مجاز read-only)، `lp_supply`/`lp_mint.supply` فعلی استخر اصلی خوانده نشده؛ تحلیل «مصونیت استخر بالغ» استنتاجی (از تاریخچه و اندازه) است نه قرائت زنجیره‌ای.
3. **رفتار `remove_liquidity` با `lp_mint.supply > lp_supply`** (S20): شاخه "bug found" عمداً virtual را به‌روز نمی‌کند؛ اثر دقیق آن در سناریوهای ترکیبی (mSOL + donation + این ناهمگامی) نیازمند تست اجرایی است — در مدل، semantics عین کد پیاده‌سازی شد ولی تأیید runtime ندارد.
4. **PDF گزارش ممیزی rent-reduction** (`Docs/audits/2026_10_marinade_rent_reduction_changes.pdf`) در این محیط قابل استخراج متن نبود؛ در صورت وجود نکته مغایر در آن سند، ارزیابی باید بازنگری شود.
5. **هزینه‌های عملیاتی حمله در عمل** (هزینه Jito bundle، رقابت با دیگر مهاجمان، احتمال شناسایی آدرس) اندازه‌گیری نشده؛ تحلیل اقتصادی این گزارش بر مبنای هزینه‌های protocol-level (کارمزد تراکنش) است.

---

*پایان گزارش فاز ۲ — MSA-01. منابع پشتیبان: `audit/poc-msa01/msa01_model.py` (مدل)، `audit/poc-msa01/model_outputs.txt` (خروجی کامل اجرا)، `audit/poc-msa01/msa01_poc.ts` (تست ادغامی اجرا‌نشده برای Phase 3).*
