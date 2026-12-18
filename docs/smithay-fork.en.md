# The Smithay fork

[← Design](design.en.md)

subline uses the `subline` branch of [joonhoekim/smithay](https://github.com/joonhoekim/smithay). When a change that is not in upstream ([Smithay/smithay](https://github.com/Smithay/smithay)) is needed, it follows this flow.

1. Make the change on the fork's `subline` branch. One change per commit, with a DCO sign-off (`git commit -s`) as smithay's rules require.
2. Add a row to the table below.
3. After review, send what is worth sending upstream as a PR. If it is accepted, note it in the table and drop it from the fork at the next upstream update.
4. If it is not accepted, it stays in the fork. Note the reason in the table.

## The branch and updating

- The `subline` branch is our commits on top of an upstream commit.
- To move upstream forward, rebase `subline` onto the new upstream commit. The previous branch is kept under the name `subline-<base commit>`.
- subline's `Cargo.lock` pins the fork's commit. When that commit is raised, `outputHashes` in `nix/package.nix` changes too ([Install](install.en.md)).
- The fork is checked out separately, as in `git clone --filter=blob:none https://github.com/joonhoekim/smithay external/smithay` (git ignores `external/`). The remote `fork` points to the fork.
- The fork's default branch is `subline`. The repository keeps the same name as upstream because GitHub allows one fork per account, so the branches of upstream PRs also go out from this repository.

## What subline did itself because the fork lacks it

These are things done in subline's code instead of changing the fork, and what could be moved over once the fork (or upstream) has it.

- **input-method-v2**: Smithay's `wayland::input_method` is tied to Smithay's `wayland::text_input` (the `TextInputHandle` in the seat's user data). The input method's text goes only to that handle's text-input, and activation comes only from that text-input's enable. subline provides text-input-v3 itself because the on-screen keyboard has to read the cursor rectangle, so the two cannot be used together. What could be moved over once the fork has it: (1) a public API on `TextInputHandle` to read the active text-input's cursor rectangle and enable state (then subline can go back to Smithay's text-input), or (2) `InputMethodHandle` taking the text-input as a trait. As for the keyboard grab, Smithay's `InputMethodKeyboardGrab` is a `KeyboardGrab`, so once set it takes every key and does not look at whether the input method is active. subline instead sends keys to the grab from the filter of the key path, after shortcuts, and only while the input method is active. Popups also cannot use Smithay's `PopupKind::InputMethod` (`PopupSurface::new` is not available outside the crate), so subline places and draws them itself.
- **The keymap of virtual-keyboard**: the fork's virtual-keyboard passes events to the `InputBackend`. If a key returned by the input method is fed into the seat keyboard's `input_from_source`, the physical keyboard (the key that went to the input method) still holds the same key, so it is absorbed, and it passes shortcuts and the input method grab again and goes back. So a virtual keyboard made by the input method's client (the device's `wl_seat` belongs to that client) is sent straight to the focused app with `input_forward`. Those of other clients (wayvnc, wtype) go through the same path as the physical keyboard. In both cases the keymap is read as the seat's. Handling a virtual keyboard that uploads its own keymap (wtype) properly needs a public API on `KeyboardHandle` to send the focused client a different keymap and then switch back (wlroots sends a changed keymap per keyboard). For now, a difference only leaves a warning.

## List of changes

| Commit | What | Why | upstream |
| --- | --- | --- | --- |
| `7784779a` | `DmabufState::create_global_with_filter_and_default_feedback_and_version`: advertises a linux-dmabuf global with feedback below v6 (v4, v5) | Smithay always advertises v6 when there is feedback. GTK 4.18 binds v6, waits for `main_device`, which v6 dropped, and dies at `tranche_done`. With v3 without feedback, Mesa cannot find the GPU and falls back to software GL | Not submitted |
| `92267d33` | `LibinputInputBackend`: takes the events that `udev_assign_seat` and `resume` queued and passes them on in `before_sleep` | libinput's fd becomes readable only at the next input. Otherwise devices that were connected at startup reach the compositor only at the first touch or key | Not submitted |
| `08d7bdc0` | `GlesFrame`: the read fence (`glFenceSync`) that was placed for every drawn texture is placed once at the end of the frame, and the textures that frame read hold it together | freedreno flushes the batch to the GPU for every fence and so submits several times per frame, and Mesa loses a little memory with each submit. With one fence, submits drop to a couple per frame. If another context writes to that texture in the middle of a frame, it waits for the previous frame's fence | Not submitted |
| `7841d28c` | A wl_surface commit after its xdg_popup is gone skips the popup's pre-commit check | A surface can still commit after its popup is destroyed (Chromium). The role data has been cleared, so it is caught as having no parent (`NotConstructed`), and with no popup to attach that error to, "surface missing from known popups" is logged as an error | Not submitted |
| `f9273515` | A sync subsurface's commits merge into one cached state until its parent takes them, and a buffer a later commit replaced is released at once | Each commit moved the transaction id on, so a sync subsurface's commits queued one by one and a replaced buffer came back only when the parent committed. GTK 3's GL area draws on a sync subsurface. Flutter's Linux embedder holds the main thread until a frame at the new size is drawn, so the window does not commit; meanwhile Mesa used up its four buffers and only repeated `wl_display.sync`, and the app hung after its first frame | Not submitted |
