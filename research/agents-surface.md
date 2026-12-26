# Agents window: что не работает на поверхности

Только чтение кода; ничего не запускалось. Пути без префикса — в `crates/agents_window/src/`.
Сверено с: [Orca](https://github.com/stablyai/orca) `91d8940`, [T3 Code](https://github.com/pingdotgg/t3code) `376f978`,
[claude-agent-acp](https://github.com/agentclientprotocol/claude-agent-acp) `05afa93` (0.120.0),
[codex-acp](https://github.com/agentclientprotocol/codex-acp) `17f3656` (2.18.0).
Порядок: сверху то, что встретится раньше и чаще.

**Общая ловушка для 6 и 8.** Обе функции адаптеры отдают только клиенту «AIR» (`_meta.jetbrains.air`).
Любая такая capability делает Flint «AIR-клиентом» (`air-extension.ts:152`), и субагенты переходят на другой
протокол (`subagent_spawned`), которого наша схема не знает. Просто добавить capability нельзя.

## 1. Нет уведомлений, когда агент закончил или ждёт ответа
- **Видно:** ушёл в другое приложение — ни уведомления, ни отметки в Dock. О вопросе или конце хода не узнаёшь.
- **Агенты:** все четыре.
- **Доказательство:** обработчик событий треда (`agents_window.rs:5128-5250`) только обновляет `AgentActivity` и сайдбар. `show_system_notification` есть в `crates/gpui/src/app.rs:1734`, но вне gpui никем не вызывается.
- **Где верно:** T3 `apps/web/src/components/ThreadNotificationCoordinator.tsx:355`; Orca `src/main/notifications/notification-delivery-service.ts`.
- **Перенести:** в `agents_window.rs` при `TurnFinished` и новом запросе, если окно не активно, показать системное уведомление; клик открывает сессию.
- **Размер:** маленький.

## 2. На стартовой странице не работают `@` и `/`
- **Видно:** в первом сообщении каждой сессии нет списка файлов по `@` и команд по `/`.
- **Агенты:** все четыре.
- **Доказательство:** `prompt_editor` (`agents_window.rs:1004`) — обычный редактор без подсказок. Они есть только в композере треда (`thread_view/suggestions.rs:113`). `docs/agents.md` описывает это как «нужен запущенный агент», но списку файлов агент не нужен.
- **Где верно:** T3 держит черновик треда в том же композере с поиском путей (`components/chat/useComposerMenuItems.ts:268`, `composerDraftStore.ts`).
- **Перенести:** `@` — `FileIndex` из `thread/mentions.rs` по выбранной папке; `/` — последний известный список команд агента.
- **Размер:** средний (только `@` — маленький).

## 3. Режим доступа нельзя выбрать при запуске, и он не запоминается
- **Видно:** каждая новая сессия — без вопросов. Кто работает в Manual, переключает каждый раз, уже после старта; первое сообщение может успеть уйти в bypass.
- **Агенты:** все четыре.
- **Доказательство:** `RememberedChoices` (`agents_window.rs:740`) хранит агента, модель, effort — режима нет. `auto_approval_request` (`thread.rs:3421`) всегда берёт самый свободный. Поведение описано в `docs/agents.md`, это продуктовое решение, но выбора на стартовой странице нет.
- **Где верно:** T3 — `runtimeMode` в черновике и настройка `defaultRuntimeMode` (`components/ChatView.tsx:1223`); Orca — `src/shared/native-chat/input/session-options/native-chat-session-option-defaults.ts:108`.
- **Перенести:** меню режима на стартовой странице + память по агенту (`agents_window.rs`, `thread.rs`).
- **Размер:** средний.

## 4. При обрыве сети и повторах — только «работает»
- **Видно:** агент минутами «думает», причина не показана.
- **Агенты:** Claude Code, Codex. omp повторы показывает (`thread.rs:4153`).
- **Доказательство:** Claude на `api_retry` шлёт предупреждение только AIR-клиенту (`claude-agent-acp/src/v1/acp-agent.ts:6154-6192`, `session-failure-extension.ts`, `isSupported`). Codex шлёт `session_info_update` с `_meta.codex.error.willRetry` (`codex-acp/src/CodexEventHandler.ts:1205-1214`), а мы читаем из этого события только `_meta.kiro` и title (`thread.rs:4056`, `thread/kiro.rs:1621`).
- **Где верно:** Orca `src/main/claude/structured/journal/claude-api-retry-row.ts`.
- **Перенести:** Codex — строка «Retrying: …» из `_meta.codex.error`. Claude — без AIR: `_meta.claudeCode.emitRawSDKMessages: [{type:"system",subtype:"api_retry"}]` в `session/new`/`load` и разбор `_claude/sdkMessage`. Файлы: `thread.rs`, `thread/claude.rs`.
- **Размер:** маленький (Codex), средний (вместе с Claude).

## 5. Stop помечает работающих фоновых субагентов Claude остановленными
- **Видно:** после Stop субагенты «Stopped» и без кнопки остановки, а на деле работают и тратят лимит; потом «оживают» с новым вызовом инструмента. Агент в незанятой сессии может быть выгружен вместе с ними.
- **Агенты:** Claude Code.
- **Доказательство:** мы объявляем `subagents`, поэтому адаптер ставит `perTaskStopAffordance`: прерывание щадит фоновых субагентов (`acp-agent.ts:11165-11176`). Мы же при `Cancelled` отменяем всех (`thread.rs:2758-2763`, `thread/child_sessions.rs:533`), кнопка требует `is_running` (`thread_view/child_session_view.rs:783`), а `has_background_work` становится false и разрешает гибернацию (`thread/sessions.rs:1313`).
- **Где верно:** протокол адаптера: каждого ребёнка останавливают своим `session/cancel` (у нас уже есть `cancel_child`, `child_sessions.rs:633`).
- **Перенести:** для Claude не додумывать отмену субагентов и их инструментов (`thread.rs`, `thread/activity.rs` в `stop_turn`), ждать их `state` от адаптера.
- **Размер:** маленький. Первым тестом проверить, что для прерванных foreground-субагентов адаптер присылает `state`.

## 6. Фоновую команду нельзя остановить
- **Видно:** dev-сервер или watch идёт в фоне, кнопки Stop нет; Stop хода его не убивает.
- **Агенты:** Claude Code, Codex. (omp — кнопка есть, Kiro — панель jobs.)
- **Доказательство:** `can_stop_background_work` — только omp (`thread/activity.rs:1015`). У Claude фоновые команды переживают прерывание (`acp-agent.ts:11174`). Метод `_session/async_task/stop` требует AIR `asyncTasks` (`async-tasks.ts:138`), см. ловушку выше.
- **Где верно:** T3 вызывает `stopTask` (`apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.ts:2520`); Orca ведёт список задач (`src/main/claude/background-tasks/`).
- **Перенести:** AIR-задачи вместе с AIR-субагентами (`acp.rs`, `thread.rs`, `thread/child_sessions.rs`) либо правка в адаптерах.
- **Размер:** средний, верхняя граница.

## 7. Не видно, какой моделью работает субагент
- **Видно:** у субагента нет бейджа модели (и effort у Claude).
- **Агенты:** Claude Code, Codex. omp показывает (effort — #167).
- **Доказательство:** оба адаптера шлют `config_option_update` в дочернюю сессию (`claude-agent-acp/src/native-subagents.ts:535-555`, `codex-acp/src/subagents/CodexSubagentEventRouter.ts:74-84`), а `ChildSessions` отбрасывает его в `_ => {}` (`thread/child_sessions.rs:510`); для дочерних сессий `model: None` (`thread_view/child_session_view.rs:296`).
- **Перенести:** сохранить модель/effort в `thread/child_sessions.rs`, показать в `thread_view/child_session_view.rs`.
- **Размер:** маленький.

## 8. Нельзя исправить отправленное сообщение и повторить с этого места
- **Видно:** ошибся в запросе — остаётся писать новое поверх; отката разговора нет.
- **Агенты:** Claude Code, Codex (в Kiro есть Rewind; omp не проверялся).
- **Доказательство:** в ленте нет действия над своим сообщением; `Retry` только для упавшего агента (`thread_view/timeline.rs:1692`). Адаптеры умеют `_session/rewind`, но лишь для AIR (`acp-agent.ts:2275-2279`, `codex-acp/src/SessionRewind.ts:16`).
- **Где верно:** T3 `components/chat/TimelineUserMessageRow.tsx` (revert у сообщения).
- **Перенести:** после решения по AIR: `acp.rs`, `thread/sessions.rs`, `thread_view/timeline.rs`.
- **Размер:** средний, верхняя граница.

## 9. `@` не предлагает папки
- **Видно:** папку через `@` выбрать нельзя, только набрать путь руками.
- **Агенты:** все четыре.
- **Доказательство:** индекс строится из файлов (`thread/mentions.rs:305-335` `git ls-files`, `walk` ниже); `prompt_blocks` пропускает каталоги (`mentions.rs:191`).
- **Где верно:** T3 `useComposerMenuItems.ts:272` (`entry.kind` — файл или папка).
- **Перенести:** добавить родительские каталоги в `FileIndex`, для них слать `ResourceLink`.
- **Размер:** маленький.

## 10. Поиск по истории не ищет в тексте разговоров
- **Видно:** сессию можно найти только по названию, ветке или проекту.
- **Агенты:** все четыре.
- **Доказательство:** `history.rs:180-190`.
- **Где верно:** Orca `src/main/ai-vault-search/query/session-search-engine.ts`.
- **Перенести:** искать хотя бы по сохранённым хвостам (`thread_store.rs`, `history.rs`); полный текст есть только у агента.
- **Размер:** средний.

## Какие пункты трогают одни файлы

| Файл | Пункты |
| --- | --- |
| `agents_window.rs` | 1, 2, 3 |
| `thread.rs` | 3, 4, 5, 6 |
| `thread/child_sessions.rs` | 5, 6, 7 |
| `thread_view/child_session_view.rs` | 7 |
| `thread/claude.rs` (client meta) | 4 |
| `acp.rs` (capabilities) | 6, 8 |
| `thread/mentions.rs` | 2, 9 |
| `history.rs` | 10 |

Параллельно без пересечений: 1, 7, 9, 10. Пункты 6 и 8 — сначала одно общее решение про AIR.

## Не доказано

- Что у Codex происходит с субагентами и фоновыми терминалами после Stop (у нас помечаются остановленными так же, `thread.rs:2758`).
- Нужен ли отдельный запрос разрешения macOS для уведомлений у собранного Flint.
- Что `_meta.claudeCode.emitRawSDKMessages` действует и при `session/load` (пункт 4).
- Kiro: отдельных поверхностных поломок чтением не найдено; протокол закрыт, сверить можно только с T3/Orca.
