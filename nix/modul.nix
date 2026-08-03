# Der Dienst, wie er im Haus laeuft.
#
# Umsetzung von `docs/betrieb.md`. Die Begruendungen stehen dort ausfuehrlich;
# hier steht bei jeder Einstellung, warum sie so ist — damit niemand sie in zwei
# Jahren "aufraeumt", ohne den Grund zu kennen.
{ config, lib, pkgs, ... }:

let
  cfg = config.services.hausautomation;

  benutzer = "hausautomation";
  zustandsverzeichnis = "/var/lib/hausautomation";

  sicherungsskript = pkgs.writeShellApplication {
    name = "hausautomation-sicherung";
    runtimeInputs = [ pkgs.sqlite pkgs.coreutils pkgs.findutils pkgs.gnugrep ];
    text = builtins.readFile ./sicherung.sh;
  };

  sicherung = mindestabstand:
    "${lib.getExe sicherungsskript} ${
      lib.escapeShellArgs [
        cfg.datenbank
        cfg.sicherung.verzeichnis
        (toString cfg.sicherung.aufbewahrungstage)
        (toString cfg.sicherung.mindestensBehalten)
        (toString mindestabstand)
      ]
    }";

  argumente = [
    "--datenbank"
    cfg.datenbank
    "--adresse"
    cfg.adresse
  ]
  ++ (if cfg.mock then [ "--mock" ] else [ "--schnittstelle" cfg.schnittstelle ]);
in
{
  options.services.hausautomation = {
    enable = lib.mkEnableOption "die Hausautomatisierung";

    paket = lib.mkOption {
      type = lib.types.package;
      description = ''
        Das zu startende Paket. Die Flake dieses Repos setzt es vor; wer das
        Modul einzeln benutzt, gibt es hier an.
      '';
    };

    schnittstelle = lib.mkOption {
      type = lib.types.str;
      default = "ethercat0";
      description = ''
        Netzwerkschnittstelle des EtherCAT-Masters. **Nicht** der vom Kernel
        vergebene Name: der haengt bei USB an der Portnummer und aendert sich
        beim Umstecken. Siehe `netzwerkkarte`.
      '';
    };

    adresse = lib.mkOption {
      type = lib.types.str;
      default = "0.0.0.0:8080";
      example = "192.168.1.10:8080";
      description = ''
        Adresse der Bedienung. Nur lokales Netz — kein Fernzugriff aus dem
        Internet, das ist ein ausdrueckliches Nicht-Ziel des Projekts.
      '';
    };

    mock = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = ''
        Simulierten Bus statt echter Hardware fahren. Fuer einen Probelauf auf
        einem Rechner ohne Schaltschrank.
      '';
    };

    datenbank = lib.mkOption {
      type = lib.types.str;
      default = "${zustandsverzeichnis}/hausautomation.sqlite";
      description = ''
        Die Konfigurationsdatenbank. Sie enthaelt die gesamte Einpflegearbeit
        und ist der einzige Teil des Systems, der sich nicht neu bauen laesst.
      '';
    };

    netzwerkkarte = {
      mac = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        example = "00:e0:4c:3d:5c:98";
        description = ''
          MAC-Adresse der EtherCAT-Karte. Ist sie gesetzt, bekommt die Karte
          ueber eine `systemd.link`-Regel den festen Namen aus
          `netzwerkkarte.name`.

          Der Grund steht in `docs/betrieb.md`: derselbe USB-Adapter hiess nach
          dem Umstecken in eine andere Buchse anders, weil die vorhersagbaren
          Namen des Kernels den USB-Port kodieren. Eine fest verdrahtete
          Schnittstelle in der Unit ist damit eine Zeitbombe — sichtbar erst,
          wenn im Haus das Licht nicht mehr schaltet.

          Beim Tausch der Karte aendert sich genau diese eine Zeile.
        '';
      };

      name = lib.mkOption {
        type = lib.types.str;
        default = "ethercat0";
        description = ''
          Der feste Name. Bewusst keiner, den der Kernel selbst vergeben
          koennte (`eth0` und Verwandte) — das gaebe Kollisionen. `ethercat0`
          sagt ausserdem, wofuer die Karte da ist.
        '';
      };
    };

    sicherung = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = ''
          Taegliche Sicherung der Datenbank und je eine vor dem Start des
          Dienstes. Standardmaessig an: die Konfiguration ist unersetzlich, und
          eine Sicherung aus Disziplin ist keine.
        '';
      };

      verzeichnis = lib.mkOption {
        type = lib.types.str;
        default = "/var/backup/hausautomation";
        description = "Wohin gesichert wird.";
      };

      zeit = lib.mkOption {
        type = lib.types.str;
        default = "03:30";
        description = ''
          Zeitpunkt der taeglichen Sicherung, in der Schreibweise von
          `OnCalendar`. Nachts, damit sie nicht mit der Bedienung
          zusammenfaellt.
        '';
      };

      aufbewahrungstage = lib.mkOption {
        type = lib.types.ints.positive;
        default = 90;
        description = ''
          Wie lange Sicherungen liegen bleiben.

          90 Tage, weil ein Fehlgriff in der Konfiguration oft erst Wochen
          spaeter auffaellt ("warum schaltet das Gaestezimmer nicht mehr?").
          Die Datei ist einige hundert Kilobyte gross; die Frist kostet also
          nichts, was der Rede wert waere.
        '';
      };

      mindestensBehalten = lib.mkOption {
        type = lib.types.ints.positive;
        default = 3;
        description = ''
          So viele Sicherungen bleiben immer stehen, auch wenn sie aelter sind
          als die Aufbewahrungsfrist. Sonst raeumte der erste Lauf nach einem
          langen Stillstand alles weg, was es noch gab.
        '';
      };

      mindestabstand = lib.mkOption {
        type = lib.types.ints.positive;
        default = 10;
        description = ''
          Mindestabstand in Minuten fuer die Sicherung **vor dem Start**.

          Der Dienst startet endlos neu; ohne diese Sperre entstuende bei einem
          Startproblem alle fuenf Sekunden eine Sicherung.
        '';
      };
    };
  };

  config = lib.mkIf cfg.enable {
    users.users.${benutzer} = {
      isSystemUser = true;
      group = benutzer;
      description = "Hausautomatisierung";
    };
    users.groups.${benutzer} = { };

    # Die Karte bekommt ihren festen Namen.
    #
    # Praefix kleiner als 99: die Voreinstellung `99-default.link` benennt sonst
    # zuerst um. Und das greift ohne systemd-networkd — `.link`-Dateien liest
    # udev, gleich ob networkd laeuft.
    systemd.network.links = lib.mkIf (cfg.netzwerkkarte.mac != null) {
      "10-ethercat" = {
        matchConfig.MACAddress = cfg.netzwerkkarte.mac;
        linkConfig.Name = cfg.netzwerkkarte.name;
      };
    };

    systemd.tmpfiles.rules = lib.mkIf cfg.sicherung.enable [
      "d ${cfg.sicherung.verzeichnis} 0750 ${benutzer} ${benutzer} -"
    ];

    systemd.services.hausautomation = {
      description = "Hausautomatisierung";
      after = [ "network.target" ];
      wantedBy = [ "multi-user.target" ];

      # **Endlos neu starten, ohne Aufgabegrenze.**
      #
      # `StartLimitIntervalSec=0` schaltet die Ratengrenze ab; ohne das greift
      # die Voreinstellung von systemd (fuenf Starts in zehn Sekunden) und der
      # Dienst bliebe stehen, bis jemand hinschaut.
      #
      # Die Entscheidung ist bewusst gefallen: Der haeufigste Grund fuer einen
      # Start-Absturz-Zyklus war ein gestoerter Bus, und der bringt den Prozess
      # seit dem Busausfall-Auftrag nicht mehr um. Was bleibt, sind Faelle wie
      # eine fehlende Netzwerkschnittstelle — und genau die kann von selbst
      # zurueckkommen: der USB-Adapter hat sich im Betrieb schon einmal
      # verabschiedet und kam nach dem Umstecken wieder. Endloses
      # Weiterversuchen holt die Steuerung dann ohne Zutun zurueck.
      startLimitIntervalSec = 0;

      serviceConfig = {
        Type = "simple";
        User = benutzer;
        Group = benutzer;

        ExecStartPre = lib.mkIf cfg.sicherung.enable
          (sicherung cfg.sicherung.mindestabstand);
        ExecStart = "${lib.getExe cfg.paket} ${lib.escapeShellArgs argumente}";

        Restart = "always";
        RestartSec = "5s";

        # Der Dienst braucht genau zwei Rechte: rohe Ethernet-Rahmen und
        # Zugriff auf die Schnittstelle. Alles andere bekommt er nicht — und
        # root schon gar nicht.
        AmbientCapabilities = [ "CAP_NET_RAW" "CAP_NET_ADMIN" ];
        CapabilityBoundingSet = [ "CAP_NET_RAW" "CAP_NET_ADMIN" ];
        NoNewPrivileges = true;

        # Echtzeit-Grenzen fuer den Buszyklus. Ohne `LimitRTPRIO` scheitert das
        # Setzen der Prioritaet mit "Operation not permitted".
        LimitRTPRIO = 99;
        LimitMEMLOCK = "infinity";

        # Legt /var/lib/hausautomation mit den richtigen Rechten an. Dort liegt
        # die Datenbank — nicht im Arbeitsverzeichnis eines Menschen.
        StateDirectory = "hausautomation";
        StateDirectoryMode = "0750";
        WorkingDirectory = zustandsverzeichnis;

        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        ReadWritePaths = lib.mkIf cfg.sicherung.enable [ cfg.sicherung.verzeichnis ];
      };
    };

    systemd.services.hausautomation-sicherung = lib.mkIf cfg.sicherung.enable {
      description = "Sicherung der Hausautomatisierungs-Konfiguration";

      serviceConfig = {
        Type = "oneshot";
        User = benutzer;
        Group = benutzer;

        # Mindestabstand 0: der taegliche Lauf soll immer sichern.
        ExecStart = sicherung 0;

        # Dieselbe Zustandsdirektive wie der Dienst: `.backup` oeffnet die
        # Datenbank schreibend und braucht dafuer das Verzeichnis, in dem
        # SQLite seine WAL-Dateien fuehrt.
        StateDirectory = "hausautomation";
        StateDirectoryMode = "0750";

        NoNewPrivileges = true;
        CapabilityBoundingSet = [ ];
        ProtectSystem = "strict";
        ProtectHome = true;
        PrivateTmp = true;
        ReadWritePaths = [ cfg.sicherung.verzeichnis ];
      };
    };

    systemd.timers.hausautomation-sicherung = lib.mkIf cfg.sicherung.enable {
      description = "Taegliche Sicherung der Hausautomatisierungs-Konfiguration";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = cfg.sicherung.zeit;
        # Holt einen versaeumten Lauf nach. Ein Rechner, der nachts aus war,
        # soll nicht einen ganzen Tag ohne Sicherung dastehen.
        Persistent = true;
      };
    };
  };
}
