# Agents

[← Design](../design.en.md)

This is how an AI agent works with subline. An agent reads the state and moves the shell with the CLI the user uses (`subline msg`). The format of the commands is in [IPC](ipc.en.md), and the document and the positions that place windows in grids and cells are in [Arrangement](arrangement.en.md).

## Principles

- **An agent is the user's hand.** What an agent calls are `subline msg` commands that the user can also call from a terminal, and what an agent did is regarded as what the user did. In [Spatial stability](../design.en.md#principles), "what the user touched" includes what an agent the user instructed touched.
- **There is no path only for agents.** A request an agent needs is open to the user through the same CLI. There is no request that only agents get and no mark that identifies an agent.
- **Permissions are not divided.** IPC connects only through the socket of the same user session, and that user's programs already belong to that user ([IPC](ipc.en.md#principles)). Write, subscribe and read permissions are not divided per client.
- **Guidance comes from the code.** The usage an agent reads is `subline msg help --json`. It is generated from the action table, so it does not drift from the code ([Help that programs read](ipc.en.md#help-that-programs-read)).
- **MCP only wraps the CLI.** Even if there is an MCP server, it does nothing that the CLI does not have.

## What an agent reads

| What it wants to know | Command |
| --- | --- |
| The requests and actions available | `subline msg help --json` |
| The items of the arrangement | `subline msg schema` |
| The state of the shell and the windows | `subline msg state` |
| The windows and splits of grids and cells | `subline msg layout [--grid N]` |
| What is shown on the screen | `subline msg shot display [name] <file>`, `shot window [id] <file>` |
| Windows opening, moving and closing, an opened app that did not arrive | `subline msg events` ([Events](ipc.en.md#events)) |

- Give `shot` a file. Without one it is left in the user's pictures folder.
- `shot window` captures the window as it last drew itself. A window that is not visible (a grid that is not shown, a closed drawer) may not have drawn since.

## What an agent changes

| What it wants to do | Command |
| --- | --- |
| Place windows in grids and cells, open apps and place them | `subline msg arrange <file or ->` |
| Open one app at a given position, move one window | `subline msg open <what to open> [position]`, `move-window <id> <position>` ([Position](arrangement.en.md#place)) |
| Ask the user to look at a window | `subline msg attention <id>` |
| Go to one window, close it | `subline msg focus-window <id>`, `close-window <id>` |
| What keys do | `subline msg perform <binding>` |

`arrange` is sent together with the revision that `layout` gave. If the user has changed the arrangement in between, it is rejected, so what the user touched is not overwritten.

## Skill

[`tools/agent/subline/SKILL.md`](../../tools/agent/subline/SKILL.md) is a skill that an agent (such as Claude Code) reads. It turns the principles above into an order of work: organizing windows by task, showing finished work as windows, checking what is shown.

- It does not write out the format of the commands and has the agent read `help --json` and `schema`. A test checks the commands the skill's files call against the usage table.
- `SKILL.md`, which is always read, holds only the common tasks. The rules for editing an arrangement document, the reasons it is refused, and presets are in [`arrange.md`](../../tools/agent/subline/arrange.md), read when needed.
- For Claude Code, it is installed with `ln -s "$PWD/tools/agent/subline" ~/.claude/skills/subline`. It is used in whichever directory the agent works.

