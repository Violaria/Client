# Shared terminology

Each interface language adds its column to this table when its catalog is started; see [../README.md](../README.md).

| Meaning | English | 简体中文 | Latina |
| --- | --- | --- | --- |
| Client brand | Armillary CLI | Armillary CLI | Armillary CLI |
| Server brand | Armillarium | Armillarium | Armillarium |
| Session | Session | 会话 | Sessio |
| Run | Run | 运行 | Exsecutio |
| Recipe | Recipe | 配方 | Formula |
| Model | Model | 模型 | Exemplar |
| Binding | Binding | 绑定 | Nexus |
| Workspace | Workspace | 工作区 | Spatium operis |
| Prompt | Prompt | 提示词 | Praeceptum |
| Permission | Permission | 权限 | Permissio |
| Worktree | Worktree | 工作树 | Arbor operis |
| Branch | Branch | 分支 | Ramus |
| Sandbox | Sandbox | 沙箱 | Harena clausa |
| Sky clock | Sky clock | 星空时钟 | Horologium caeleste |
| Stage | Stage | 星空舞台 | Scaena caelestis |
| Observing location | Observing location | 观测位置 | Locus observationis |

Latin is an authored interface language. Numeric selectors `[1]` / `[other]` are
explicit; no host-provided Latin plural or date support is assumed. All clients use
UTC `YYYY-MM-DD HH:mm UTC` and ungrouped decimal counts. User text is unchanged.
Fluent resources use messages, variables, multiline text and exact-number selects;
attributes, terms, platform functions and implicit locale formatting are excluded
from this shared first-release subset. Brand names never receive Chinese aliases.

The initial Latin strings were reviewed for shared nouns, gender of Session/Run
states, imperatives and neutral infinitive action labels. Human Latin copy review
may refine wording; missing Latin strings are a release failure, not an English fallback.
