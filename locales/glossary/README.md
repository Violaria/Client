# Shared terminology

Each interface language adds its column to this table when its catalog is started; see [../README.md](../README.md).

| Meaning | English | 简体中文 | Latina | Français | Deutsch | Español | Português | Português (Portugal) | Italiano | Русский | Ελληνικά | 繁體中文 | 日本語 | العربية | עברית | فارسی | संस्कृतम् | Quenya |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Client brand | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI | Armillary CLI |
| Server brand | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium | Armillarium |
| Session | Session | 会话 | Sessio | Session | Sitzung | Sesión | Sessão | Sessão | Sessione | Сеанс | Συνεδρία | 工作階段 | セッション | جلسة | הפעלה | نشست | सत्रम् | Yomenië |
| Run | Run | 运行 | Exsecutio | Exécution | Ausführung | Ejecución | Execução | Execução | Esecuzione | Запуск | Εκτέλεση | 執行 | 実行 | تشغيل | הרצה | اجرا | निष्पादनम् | Carië |
| Recipe | Recipe | 配方 | Formula | Recette | Rezept | Receta | Receita | Receita | Ricetta | Рецепт | Συνταγή | 配方 | レシピ | وصفة | מתכון | دستورالعمل | विधानम् | Carmë |
| Model | Model | 模型 | Exemplar | Modèle | Modell | Modelo | Modelo | Modelo | Modello | Модель | Μοντέλο | 模型 | モデル | نموذج | מודל | مدل | प्रतिरूपम् | Canta |
| Binding | Binding | 绑定 | Nexus | Liaison | Bindung | Vinculación | Vínculo | Associação | Associazione | Привязка | Αντιστοίχιση | 繫結 | バインド | ربط | שיוך | اتصال | बन्धनम् | Nútë |
| Workspace | Workspace | 工作区 | Spatium operis | Espace de travail | Arbeitsbereich | Espacio de trabajo | Espaço de trabalho | Área de trabalho | Area di lavoro | Рабочая область | Χώρος εργασίας | 工作區 | ワークスペース | مساحة العمل | סביבת עבודה | فضای کاری | कार्यक्षेत्रम् | Mótanórë |
| Prompt | Prompt | 提示词 | Praeceptum | Invite | Prompt | Instrucción | Prompt | Instrução | Prompt | Промпт | Προτροπή | 提示詞 | プロンプト | موجّه | הנחיה | پرامپت | निर्देशः | Canwa |
| Permission | Permission | 权限 | Permissio | Autorisation | Berechtigung | Permiso | Permissão | Permissão | Autorizzazione | Разрешение | Άδεια | 權限 | 権限 | إذن | הרשאה | مجوز | अनुमतिः | Lávië |
| Worktree | Worktree | 工作树 | Arbor operis | Arbre de travail | Arbeitsbaum | Árbol de trabajo | Árvore de trabalho | Árvore de trabalho | Albero di lavoro | Рабочее дерево | Δέντρο εργασίας | 工作樹 | 作業ツリー | شجرة العمل | עץ עבודה | درخت کاری | कार्यवृक्षः | Mótalda |
| Branch | Branch | 分支 | Ramus | Branche | Branch | Rama | Branch | Ramo | Ramo | Ветка | Κλάδος | 分支 | ブランチ | فرع | ענף | شاخه | शाखा | Olba |
| Sandbox | Sandbox | 沙箱 | Harena clausa | Bac à sable | Sandbox | Entorno aislado | Ambiente isolado | Ambiente isolado | Ambiente isolato | Песочница | Απομονωμένο περιβάλλον | 沙箱 | サンドボックス | بيئة معزولة | סביבה מבודדת | محیط ایزوله | पृथक्कृतक्षेत्रम् | Varinórë |
| Sky clock | Sky clock | 星空时钟 | Horologium caeleste | Horloge céleste | Sternenuhr | Reloj celeste | Relógio celeste | Relógio celeste | Orologio celeste | Звёздные часы | Αστρικό ρολόι | 星空時鐘 | 星空時計 | ساعة السماء | שעון השמיים | ساعت آسمان | नक्षत्रघटी | Elenlúmë |
| Idle screen | Idle screen | 待机画面 | Imago otii | Écran de veille | Ruhebildschirm | Pantalla de reposo | Tela de espera | Ecrã de espera | Schermata di attesa | Экран ожидания | Οθόνη αναμονής | 待機畫面 | 待機画面 | شاشة الانتظار | מסך המתנה | صفحهٔ انتظار | विश्रामपटलम् | Meneltal |
| Observing location | Observing location | 观测位置 | Locus observationis | Lieu d’observation | Beobachtungsort | Lugar de observación | Local de observação | Local de observação | Luogo di osservazione | Место наблюдения | Τόπος παρατήρησης | 觀測位置 | 観測地点 | موقع الرصد | אתר תצפית | محل رصد | निरीक्षणस्थानम् | Tirista |

Latin is an authored interface language. Numeric selectors `[1]` / `[other]` are
explicit; no host-provided Latin plural or date support is assumed. All clients use
UTC `YYYY-MM-DD HH:mm UTC` and ungrouped decimal counts. User text is unchanged.
Fluent resources use messages, variables, multiline text and exact-number selects;
attributes, terms, platform functions and implicit locale formatting are excluded
from this shared first-release subset. Brand names never receive Chinese aliases.

The initial Latin strings were reviewed for shared nouns, gender of Session/Run
states, imperatives and neutral infinitive action labels. Human Latin copy review
may refine wording; missing Latin strings are a release failure, not an English fallback.

The Quenya catalog uses Neo-Quenya in Latin letters. The software terms in this
table are project conventions. The web console derives its Tengwar version from
the same catalog. Keep commands, literal arguments and key labels in Latin
letters when adding text. The consonant clusters and vowel signs follow the
[classical Quenya mode](https://eldamo.org/intro-quenya/eldamo-intro-quenya-05.html).
