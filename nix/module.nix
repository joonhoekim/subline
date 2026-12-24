# The NixOS side of what tools/session/install-debian.sh installs: the session entry, the portal
# choice, a polkit agent, and optionally subline as greetd's login screen or a uwsm session.
self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.subline;
in
{
  options.programs.subline = {
    enable = lib.mkEnableOption "the subline Wayland session";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.subline;
      description = "The subline package (compositor, settings app, session entry).";
    };
    greeter = lib.mkEnableOption "subline as greetd's login screen, listing every installed session";
    fonts = lib.mkOption {
      type = lib.types.listOf lib.types.package;
      default = [
        pkgs.noto-fonts
        pkgs.noto-fonts-cjk-sans
        pkgs.noto-fonts-color-emoji
      ];
      defaultText = lib.literalExpression "[ pkgs.noto-fonts pkgs.noto-fonts-cjk-sans pkgs.noto-fonts-color-emoji ]";
      description = "Fonts for the scripts of every input language, which the shell and apps fall back to. An empty list leaves the system's fonts as they are.";
    };
    uwsm = lib.mkEnableOption "a second session entry started through uwsm, which then sets up the systemd environment";
  };

  config = lib.mkIf cfg.enable (
    lib.mkMerge [
      {
        environment.systemPackages = [
          cfg.package
          # X11 apps; subline finds it on PATH and runs without it.
          pkgs.xwayland-satellite
          # Video in capture mode; without it, photos only.
          pkgs.wf-recorder
          # Its polkit actions, for the settings app's printers page.
          pkgs.cups-pk-helper
        ];
        services.displayManager.sessionPackages = [ cfg.package ];
        # subline-session.target, which subline starts and stops.
        systemd.packages = [ cfg.package ];
        # 71-subline-touchpad.rules: the seat's user may read touchpads (touchpad.edge_continue).
        services.udev.packages = [ cfg.package ];

        xdg.portal = {
          enable = true;
          extraPortals = [ pkgs.xdg-desktop-portal-gtk pkgs.xdg-desktop-portal-wlr cfg.package ];
          # tools/session/subline-portals.conf
          config.subline = {
            default = [ "gtk" ];
            "org.freedesktop.impl.portal.Secret" = [ "gnome-keyring" ];
            "org.freedesktop.impl.portal.Screenshot" = [ "wlr" ];
            "org.freedesktop.impl.portal.ScreenCast" = [ "wlr" ];
            "org.freedesktop.impl.portal.Wallpaper" = [ "subline" ];
            "org.freedesktop.impl.portal.Settings" = [ "subline" "gtk" ];
            "org.freedesktop.impl.portal.Inhibit" = [ "subline" ];
            "org.freedesktop.impl.portal.GlobalShortcuts" = [ "subline" ];
          };
          # tools/session/xdpw-subline.ini: nixpkgs' xdpw is 0.8 or later. The module passes this
          # file with -c, so it holds in other sessions too.
          wlr = {
            enable = true;
            settings.screencast = {
              max_fps = 30;
              chooser_type = "dmenu";
              chooser_cmd = "${cfg.package}/bin/subline msg choose-share --dmenu";
            };
          };
        };

        security.polkit.enable = true;
        # The compositor asks it to go ahead of the session's programs for the CPU.
        security.rtkit.enable = lib.mkDefault true;
        # The settings app's printers page changes CUPS' queues through this, which asks polkit.
        # Printing itself (services.printing, avahi to find printers) is the system's to turn on;
        # without it the page says the print service does not answer.
        services.dbus.packages = [ pkgs.cups-pk-helper ];
        # The lock screen checks the account password through this service.
        security.pam.services.subline = { };
        # Debian starts mate-polkit from XDG autostart; here a unit does, under either target
        # the session reaches (subline's own start, or uwsm's graphical-session).
        systemd.user.services.subline-polkit-agent = {
          description = "polkit authentication agent for subline";
          wantedBy = [
            "xdg-desktop-autostart.target"
            "graphical-session.target"
          ];
          partOf = [ "graphical-session.target" ];
          unitConfig.ConditionEnvironment = "XDG_CURRENT_DESKTOP=subline";
          serviceConfig = {
            ExecStart = "${pkgs.mate-polkit}/libexec/polkit-mate-authentication-agent-1";
            Restart = "on-failure";
          };
        };

        fonts.packages = cfg.fonts;

        # The accent colour is told to GTK apps through gsettings.
        programs.dconf.enable = lib.mkDefault true;
      }

      (lib.mkIf cfg.uwsm {
        programs.uwsm = {
          enable = true;
          waylandCompositors.subline = {
            prettyName = "subline";
            comment = "subline started by uwsm";
            binPath = "${cfg.package}/bin/subline-session";
          };
        };
      })

      (lib.mkIf cfg.greeter {
        services.greetd = {
          enable = true;
          # A switch does not restart greetd, which keeps the command it started with. Paths of
          # the current system rather than of this build let the next greeter be the new one.
          # The greeter's environment has no XDG_DATA_DIRS of the system's; it lists the sessions
          # from there.
          settings.default_session.command = "env XDG_DATA_DIRS=/etc/subline/greeter /run/current-system/sw/bin/${cfg.package.meta.mainProgram} --greeter";
          # A DRM compositor owns the VT itself; the text greeter's TTYReset and VHangup are not for it.
          useTextGreeter = false;
        };
        environment.etc."subline/greeter".source = "${config.services.displayManager.sessionData.desktops}/share";
        # The greeter keeps the last user and session, and the display arrangement, in its home;
        # nixpkgs gives it /var/empty, where those writes fail silently.
        users.users.${config.services.greetd.settings.default_session.user} = {
          home = lib.mkDefault "/var/lib/greeter";
          createHome = lib.mkDefault true;
        };
        # Each session leaves its look here for the login screen (sticky: no one takes another's).
        systemd.tmpfiles.rules = [ "d /var/lib/subline/looks 1777 root root -" ];
      })
    ]
  );
}
