# Printers

[← Design](../design.en.md)

This is what the printers page of the settings app does and what it does it with. Printing is the job of CUPS, and subline only shows it and calls it. The compositor has no printer state, no tile and no provider layer for it. The print dialog belongs to the app (GTK, the portal).

## What it does

| Group | What is shown | What can be done |
| --- | --- | --- |
| Printers | For each CUPS queue the name, whether it is the default, the state (Ready, Printing, Paused, Not taking jobs), what the printer reports (out of paper, jam, ink, cover, not reachable), and the number of waiting jobs | Make default, test print (one line of text), resume (shown only when paused), remove (asks, then removes) |
| Printers found on the network | Printers the network announces that are not queues yet | Add ("Drivers" below). If there was no default printer, it becomes the default |
| Waiting to print | Jobs that are not finished (only when there are any) | Cancel |
| Other | | Add by address (`192.168.0.10`, `ipp://…`), open the CUPS pages (`localhost:631`) in the browser |

- **Scope**: classes, sharing and access policy, and printer options are left to the CUPS pages. The settings app does not rebuild the CUPS administration tool.
- While the page is showing it reads again every 4 seconds, and it listens to the network for 3 seconds when the page appears and when "Look again" is pressed.
- If CUPS does not answer (it is not running or the tools are missing), the page says so in place of the list.

## Drivers

Adding is one press of a button, and the page settles the driver as far as it can.

1. It tries adding with driverless printing (IPP Everywhere). Recent printers finish here.
2. If that fails, it looks among the drivers CUPS has (`lpinfo -m`, readable without authentication) for one that has every word of the model the printer announced. If there is exactly one, it adds with that.
3. If there are several or none, it shows a list to choose from: the likely ones, then those of the same maker (up to 600), with search at the top.
4. If there is not a single driver of that maker, or none is chosen, it does not add and says why.

- When adding with a driver, if the printer announced an address that takes raw output (`_pdl-datastream._tcp`, `socket://` on port 9100), that is used. Printers that need a driver often answer IPP poorly (the Brother MFC-1910W speaks only IPP 1.0, and the path it announces is a 404).
- Drivers are not downloaded. Linux has no such place, and a driver is a package that comes with filter programs. Which drivers exist is decided by the system (NixOS: `services.printing.drivers`). With the common free drivers (brlaser, gutenprint, hplip, splix, foo2zjs, epson-escpr) installed beforehand, most printers finish at step 2.

## What it does it with

| Task | Method | Reason |
| --- | --- | --- |
| Reading queues, the default and jobs | IPP requests (`CUPS-Get-Printers`, `CUPS-Get-Default`, `Get-Jobs`) given to `ipptool -c ipp://localhost/` on standard input, received as CSV | The sentences of `lpstat` follow the locale and do not give the reasons for a state. No IPP crate or linking to libcups is needed |
| Finding on the network | `ippfind` (DNS-SD) | Needs no privileges. CUPS's device list (`lpinfo`, cups-pk-helper's `DevicesGet`) asks for administrator authentication |
| Add, remove, default, resume, cancel a job | cups-pk-helper on the system bus (`org.opensuse.CupsPkHelper.Mechanism`: `PrinterAdd` (driver `everywhere`), `PrinterDelete`, `PrinterSetDefault`, `PrinterSetEnabled`, `PrinterSetAcceptJobs`, `JobCancelPurge`) | polkit decides the privileges and the authentication agent asks. This is the same method as GNOME's printers panel |
| Test print | One line of text to `lp -d <queue>` | CUPS's test page file is in a different place on each distribution |

- The tools are found on PATH (`ipptool`, `ippfind`, `lp`: they come with CUPS).
- On NixOS, subline's module installs cups-pk-helper. Turning on printing itself (`services.printing`, and avahi, which finding uses) is the system's job.
- Adding takes two steps, CUPS making the queue and then asking the printer what it prints, so with a printer that does not answer it takes about half a minute, and a paused queue is visible during that time. If it fails, cups-pk-helper removes that queue and the page gives the reason (it did not answer, it needs a driver). If it ended as a queue without a driver (`Local Raw Printer`), the page removes it.
- The address of a found printer is a `.local` name. For CUPS to resolve that name, the system's name lookup must include mDNS (NixOS: `services.avahi.nssmdns4 = true`). Without it, finding works but adding ends with "It did not answer CUPS". On a network with a DNS that answers an address even for names that do not exist (some carriers), `.local` must also be kept from going to that DNS: nss-mdns steps back when the DNS says it knows `local`.
- CUPS gives out the names and owners of jobs only when it knows the name of the requesting user (`requesting-user-name`).

## What remains

- Finding USB printers, changing the driver after adding, and the defaults of printer options (paper size, duplex, color) are not decided ([Open questions](open-questions.en.md)). For now, options are set in the app's print dialog.
- The page does not receive CUPS notifications to update right away: it asks every 4 seconds.
