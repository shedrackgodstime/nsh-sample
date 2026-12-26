# UI Design Research Guide

**Goal:** solve each design problem once, record the decision, and reuse it.

## Guides by problem

| Problem | Read |
|---|---|
| Looks, spacing, hierarchy, colour | [Refactoring UI](https://refactoringui.com) (paid) |
| Responsive layout | [Every Layout](https://every-layout.dev), [Material 3](https://m3.material.io) |
| Mobile navigation and controls | [Apple HIG](https://developer.apple.com/design/human-interface-guidelines), [Material 3](https://m3.material.io) |
| Forms, sign-up, user tasks | [GOV.UK Design System](https://design-system.service.gov.uk) |
| Dashboards, tables, dense data | [IBM Carbon](https://carbondesignsystem.com) |
| Offline and sync states | [Offline First](https://offlinefirst.org), [Local-first software](https://www.inkandswitch.com/essay/local-first/) |
| Why users behave that way | [Laws of UX](https://lawsofux.com) |
| Auditing a screen | [10 usability heuristics](https://www.nngroup.com/articles/ten-usability-heuristics/) |
| Accessibility | [WCAG 2.2](https://www.w3.org/TR/WCAG22/), [quick reference](https://www.w3.org/WAI/WCAG22/quickref/) |

## Reading order

1. **Refactoring UI**
2. **GOV.UK Design System**, which documents patterns for whole tasks, not just components
3. Everything else as reference, looked up when a problem comes up

## Problems to solve first

- [ ] Auth
- [ ] Forms
- [ ] Lists
- [ ] Navigation
- [ ] Loading
- [ ] Errors
- [ ] Offline

## Mobile and desktop layouts

| Width (dp) | Navigation | Content |
|---|---|---|
| Under 600 (phone) | Bottom bar | One column |
| 600–839 (tablet) | Side rail | One or two panes |
| 840 and up (desktop) | Rail or sidebar | Two panes, such as list and detail |

- Design the phone layout first, then decide what gains space on larger screens.
- Don't just stretch the phone screen.

**Read:** [Material 3 window size classes](https://m3.material.io/foundations/layout/applying-layout/window-size-classes), [Apple HIG](https://developer.apple.com/design/human-interface-guidelines), [Every Layout](https://every-layout.dev)

## User flows

### Solve these once

- [ ] Sign up, log in, password recovery
- [ ] First launch to first useful action
- [ ] Create, edit, delete
- [ ] Search and filter
- [ ] Payment
- [ ] Offline action, sync, conflict
- [ ] Permission requests and error recovery

### Rules

- One goal per flow, one main action per screen.
- Ask for information only when you need it.
- Prefer undo to confirmation, except when an action can't be reversed.
- Always design the failure path.

### Keep for each flow

1. The diagram, including failures
2. The screen templates
3. The logic, as a module

```text
Open → Enter email → Get code → Verify → Home
Failures: wrong code → retry · no network → save and resume
```

## GOV.UK patterns

[Browse all patterns](https://design-system.service.gov.uk/patterns/)

| Need | Patterns |
|---|---|
| Asking for information | Addresses, bank details, dates, email addresses, names, passwords |
| Helping users act | Check answers, confirm an email address, create a username, create an account |
| Page types | Start, question, confirmation, task list |

**Read first:** create an account, confirm an email address, question pages.

**Adapt for my users:** phone number sign-up, OTP, patchy networks, local payment habits.

## Free MCP servers for agents

| MCP | Covers |
|---|---|
| [ui-ux-pro-mcp](https://github.com/redf0x1/ui-ux-pro-mcp) | Styles, UX rules, iOS and Material 3 |
| [saglitzdesign-mcp](https://glama.ai/mcp/servers/HalidSaglam/saglitzdesign-mcp) | Web, iOS, Android, macOS, review checklists |
| [GOV.UK Design System MCP](https://pypi.org/project/govuk-design-system-mcp/) | Components, patterns, styles |
| [Apple Design MCP](https://github.com/traviskirton/apple-design-mcp) | HIG, symbols, UI kits, screen sizes |

[Mobbin's official MCP](https://mobbin.com/mcp) needs a paid plan.

**Suggested:** GOV.UK plus ui-ux-pro.

- This file is the final authority. MCP output is reference only.
- These are untested community projects. Read the code before running one.

## Decision entry template

Copy this block for each problem.

```markdown
### Problem: (e.g. user submits while offline)

- **Pattern chosen:**
- **Why:**
- **Source:**
- **Break this rule when:**
```

When two guides disagree, pick one and write down why.
