# Why subline exists

[← README](../README.md)

subline began with one tablet. This document tells what I wanted and which thoughts led to this shape. The current behavior is in [Design](design.en.md).

## It began with a tablet

It began with an 8.8-inch tablet sold with Android, the Lenovo Legion Tab Y700. It is a size where, held in two hands, the thumbs reach most of the screen. To run Linux on it I did the separate work of bringing the device up on a mainline kernel (mainlining), and what was left after the kernel became subline's share.

## The first idea was a Hyprland plugin

The environment I used every day was Hyprland. So at first I meant to add a plugin for touch to Hyprland.

I have used Hyprland, GNOME and KDE. All three are well-made desktops, and in front of a mouse and a keyboard each has clear strengths. On a tablet held in the hands, though, things are different. They were not as easy as Android or iPadOS, which treat mobile as first-class from the start, and it was not easy to close that difference to fit the hand either.

## Copying a mobile OS is not the answer either

That said, I did not think I would like it if the design of iPadOS or Android were simply brought over. Apps that run on Linux are different from mobile apps. So I first thought about how the two differ.

1. **Linux apps are always running.** They do not stop because nobody is looking. A window that has left the screen keeps doing its work.
2. **What suits them is a window manager, not a split screen.** More than putting two apps side by side for a moment, as a mobile split view does, the management that existing window managers have provided (placing, splitting and moving windows) fits these apps.

## A grid instead of numbered workspaces

I spent the longest on the second point.

BSP tiling is comfortable. But when workspaces are lined up by number, 1, 2, 3, it is awkward with fingers. How do you get from 3 to 8? By pressing a small number in the top bar?

I have always thought niri's space is beautiful. Windows scroll left and right without end, and workspaces are added one by one below. I did not like the rows growing downward, though. The start is always a corner (the top).

So what came to mind is a grid of fixed size that starts in the middle. One grid is one workspace, and a cell is the size of the screen. Starting from the middle cell, there is a neighbor one swipe away in every direction, and inside a cell windows are split with BSP. Why it has this shape is told at length in [Why a grid](design/why-grid.en.md).

## So, Smithay

It was hard to put this space on top of an existing compositor as a plugin. To drag between cells with the fingers, catch them again mid-drag, and have zooming out become the overview, drawing and input have to be in hand from the start. So I decided to build the compositor myself on [Smithay](https://github.com/Smithay/smithay).

Once the compositor was in hand, I wanted the top bar, dock, home, on-screen keyboard and lock screen to follow the same gestures too. As they came inside one by one, what started as a window manager became today's subline, which is close to a desktop environment.

The name comes from mainlining. The kernel went up to the main line, and what fills in the experience above it is the sub line.

## Built together with agents

For one person, the compositor, the shell and the settings app are a lot of code. For the vast implementation and refactoring, and for analyzing and automating tests, developing together with coding agents was essential. The rules the agents follow are in [AGENTS.md](../AGENTS.md).

## Even without touch

It began with touch, but subline is now the desktop of almost every Linux device I own. That includes a desk with only a keyboard and a mouse and no touch screen.

A grid that starts in the middle, a space where what was not touched stays as it was, and a shortcut for every action give the same comfort to fingers and to a keyboard. For me at least, no desktop is more comfortable than this.

## On the Mac too

I wanted the same window management on the Mac, so I forked [rift](https://github.com/acsandmann/rift), a tiling window manager for macOS, and made [rift-grid](https://github.com/joonhoekim/rift-grid). It lays out rift's virtual workspaces as a grid of cells and draws window borders itself. The shell is macOS's own.
