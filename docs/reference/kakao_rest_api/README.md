# Kakao REST API calls used by kakao-task

Summary of the official documents, read on 2026-12-30. The documents are
not copied here. Items marked **Unknown** are not stated in them and must
be measured in phase 1.

## Sources

| Topic         | URL                                                               |
|---------------|-------------------------------------------------------------------|
| Talk Calendar | <https://developers.kakao.com/docs/latest/ko/talkcalendar/common>   |
| Task calls    | <https://developers.kakao.com/docs/latest/ko/talkcalendar/rest-api> |
| Login         | <https://developers.kakao.com/docs/latest/ko/kakaologin/rest-api>   |
| Token life    | <https://developers.kakao.com/docs/latest/ko/kakaologin/common>     |
| Error format  | <https://developers.kakao.com/docs/latest/ko/rest-api/reference>    |
| Permission    | <https://developers.kakao.com/docs/latest/ko/getting-started/permission> |
| Quota         | <https://developers.kakao.com/docs/latest/ko/getting-started/quota> |

## Login

| Step      | Call                                            | Parameters |
|-----------|-------------------------------------------------|------------|
| Authorize | `GET https://kauth.kakao.com/oauth/authorize`   | `client_id`, `redirect_uri`, `response_type=code`, `scope=talk_calendar_task`, `state` |
| Token     | `POST https://kauth.kakao.com/oauth/token`      | `grant_type=authorization_code`, `client_id`, `redirect_uri`, `code`, `client_secret` |
| Refresh   | `POST https://kauth.kakao.com/oauth/token`      | `grant_type=refresh_token`, `client_id`, `refresh_token`, `client_secret` |
| Consent   | `GET https://kapi.kakao.com/v2/user/scopes`     | Bearer token, optional `scopes` |

- `talk_calendar_task` is set to "consent while in use", so a plain login
  does not ask for it. The request must name it in `scope`.
- An access token from a REST API login lasts 6 hours and a refresh token
  2 months.
- A refresh response carries a new `refresh_token` only when the old one
  has less than 1 month left. The old one is then invalid, so the new one
  must be saved before anything else happens.
- `client_secret` is required while it is enabled for the key.
- A failed token call answers with `error` and `error_code` instead of
  `code`. `invalid_grant` (KOE322) means that the refresh token is
  expired or unknown, `invalid_client` (KOE010) that the client secret is
  wrong. Both need a new login. KOE237 means too many token requests.
- **Unknown:** PKCE support. The login page does not describe it, so
  `state` is the protection used.

## Tasks

Base URL `https://kapi.kakao.com/v1/api/calendar`.

| Call                  | Parameters | Notes |
|-----------------------|------------|-------|
| `GET /tasks`          | `from`, `to` as `yyyyMMdd`, at most 31 days apart; `task_status` = `TODO`, `COMPLETED` or `ALL`; `task_filter`; `offset`; `limit` up to 1000 | Paged through `has_next` |
| `GET /tasks`          | `task_id`  | One task, also as a `tasks` list, without `has_next`. All other parameters are ignored |
| `POST /complete/task` | `task_id`, `complete` = `true` or `false` | Returns `task_id` |

Fields the program reads: `task_id`, `content`, `status` (`SCHEDULED`,
`COMPLETED`, `DELAYED`), `authorized` (whether it may be changed),
`due_info.due_date`, `due_info.alarm_time`, `due_info.recur`.

- `offset` counts tasks, not pages: the documented `after_url` of a first
  page with `limit=4` has `offset=4`.
- Without `task_status` only `TODO` tasks are returned.
- `POST /complete/task` takes a form body.
- **Unknown:** whether `to` itself is included. The program lets
  neighbouring windows share a day, but the last day of a range has no
  neighbour, so check L2 must look at it.

`create/task`, `update/task` and `delete/task` exist and are deliberately
not used.

## Errors

| Code | HTTP | Meaning                        | Program's reaction                  |
|------|------|--------------------------------|-------------------------------------|
| -401 | 401  | Token invalid                  | Refresh once, then ask for a login  |
| -402 | 403  | Scope not granted              | Stop, ask for a login               |
| -5   | 403  | App has no permission          | Stop, report                        |
| -10  | 400  | Request limit exceeded         | Stop until a later run              |

Kakao advises handling errors by `code`, because message text can change.

## Unknowns to measure

| No. | Question | Why it matters |
|-----|----------|----------------|
| U1  | Can this app complete a task created by another app or by hand in KakaoTalk? | Decides whether the project is possible |
| U2  | What does `authorized` say for those tasks? | Safety filter |
| U3  | Does every window return all tasks without a due date? | A task must not be missed |
| U4  | How many calls a day does an app without the extra permission get? | Schedule limit |
| U5  | What does completing a recurring task do? | Not tested on real tasks. They stay excluded |

An app without the Talk Calendar permission can be used only by its own
members, and only to a limited extent for testing. The operator is a
member of the app, so this fits personal use, but the exact allowance is
not published (U4).
