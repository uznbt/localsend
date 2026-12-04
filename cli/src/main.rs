mod app;
mod banner;
mod device_list;
mod picker;
mod sanitize;
mod send_task;
mod slots;
mod storage;
mod ui;
mod util;

use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

#[derive(Subcommand)]
pub enum Command {
    /// Send one or more files or directories, or a text message
    Send {
        /// Destination device: an exact alias or IP address
        #[arg(long, value_name = "TARGET")]
        to: Option<String>,

        /// Send this text as a message instead of files; `-` reads it from stdin
        #[arg(long, value_name = "TEXT", requires = "to", conflicts_with = "paths")]
        text: Option<String>,

        /// Files or directories to send (directories are collected recursively)
        #[arg(value_name = "PATH", required_unless_present = "text", num_args = 1..)]
        paths: Vec<PathBuf>,
    },

    /// Send and receive with Google Quick Share (Nearby Share) on the LAN
    #[command(name = "quickshare")]
    QuickShare {
        #[command(subcommand)]
        command: QuickShareCommand,
    },

    /// Send and receive with Apple AirDrop over AWDL (Linux, needs root)
    #[command(name = "airdrop")]
    AirDrop {
        #[command(subcommand)]
        command: AirDropCommand,
    },
}

#[derive(Subcommand)]
pub enum QuickShareCommand {
    /// Receive files and text from Quick Share senders
    Receive {
        /// TCP port of the receiver
        #[arg(long, default_value_t = 53318)]
        port: u16,

        /// Device type announced over mDNS
        #[arg(long, value_enum, default_value_t = DeviceType::Laptop)]
        device_type: DeviceType,

        /// Accept every transfer without asking
        #[arg(long)]
        yes: bool,
    },

    /// Send files, a directory or a text message to a Quick Share device
    Send {
        /// Receiver alias, endpoint ID or IP address, as discovered over mDNS
        #[arg(long, value_name = "TARGET")]
        to: Option<String>,

        /// Connect directly to this address instead of using mDNS
        #[arg(long, value_name = "IP:PORT")]
        address: Option<String>,

        /// Send this text instead of files; `-` reads it from stdin
        #[arg(long, value_name = "TEXT", conflicts_with = "paths")]
        text: Option<String>,

        /// Device type this sender claims
        #[arg(long, value_enum, default_value_t = DeviceType::Laptop)]
        device_type: DeviceType,

        /// Files or directories to send (directories are collected recursively)
        #[arg(value_name = "PATH", required_unless_present = "text", num_args = 1..)]
        paths: Vec<PathBuf>,
    },
}

/// The AirDrop over AWDL subcommands.
#[derive(Subcommand)]
pub enum AirDropCommand {
    /// Receive files from AirDrop senders on the AWDL link
    Receive {
        /// Monitor-mode interface to transmit and receive on
        #[arg(long, default_value = "wlan0")]
        monitor: String,

        /// TUN interface to create for the AWDL IPv6 link
        #[arg(long, default_value = "awdl0")]
        tun: String,

        /// Channel to stay on
        #[arg(long, default_value_t = 149)]
        channel: u8,

        /// Follow the 16-slot channel sequence and retune every window
        #[arg(long)]
        hop: bool,

        /// Accept every transfer without asking
        #[arg(long)]
        yes: bool,

        /// Stop after this many seconds instead of waiting for Ctrl+C
        #[arg(long, value_name = "SECONDS")]
        duration: Option<u64>,
    },

    /// Send files to an AirDrop receiver on the AWDL link
    Send {
        /// Monitor-mode interface to transmit and receive on
        #[arg(long, default_value = "wlan0")]
        monitor: String,

        /// TUN interface to create for the AWDL IPv6 link
        #[arg(long, default_value = "awdl0")]
        tun: String,

        /// Channel to stay on
        #[arg(long, default_value_t = 149)]
        channel: u8,

        /// Follow the 16-slot channel sequence and retune every window
        #[arg(long)]
        hop: bool,

        /// Receiver name, matched against the mDNS instance
        #[arg(long, value_name = "NAME", conflicts_with = "address")]
        to: Option<String>,

        /// Connect to this link-local IPv6 address instead of using mDNS
        #[arg(long, value_name = "IP")]
        address: Option<String>,

        /// How long to wait for a receiver to appear
        #[arg(long, default_value_t = 15, value_name = "SECONDS")]
        wait: u64,

        /// Files to send
        #[arg(value_name = "PATH", required = true, num_args = 1..)]
        paths: Vec<PathBuf>,
    },
}

/// The device type a Quick Share endpoint announces.
#[derive(Clone, Copy, Debug, Eq, PartialEq, ValueEnum)]
pub enum DeviceType {
    Phone,
    Tablet,
    Laptop,
}

/// LocalSend CLI
#[derive(Parser)]
#[command(name = "localsend-cli", version, about, after_help = HELP_SECTIONS)]
pub struct Args {
    /// Device name shown to other devices [default: config.toml, else the hostname]
    #[arg(long, env = "LOCALSEND_ALIAS")]
    pub alias: Option<String>,

    /// Port of the HTTP server [default: config.toml, else 53317]
    #[arg(long, env = "LOCALSEND_PORT")]
    pub port: Option<u16>,

    /// Directory where received files are saved [default: config.toml, else the Downloads folder]
    #[arg(long, env = "LOCALSEND_DESTINATION")]
    pub destination: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

const HELP_SECTIONS: &str = "Events:\n  \
                             D      Discovery\n  \
                             S      Sending files\n  \
                             R      Receiving files\n\
                             \nHotkeys:\n  \
                             1-9    Send files to the device with that number\n  \
                             D      Show the paired and discovered devices\n  \
                             W+S    Toggle share via link: serve files to browsers over plain HTTP\n  \
                             W+R    Toggle receive via link: let browsers upload files over plain HTTP\n  \
                             Y/N/P  Accept / Decline / Accept-and-Pair an incoming request\n  \
                             Ctrl+C Cancel the current transfer or request, or quit when idle\n \
                             \nEnvironment Variables:\n  \
                             XDG_CONFIG_HOME, LOCALSEND_ALIAS, LOCALSEND_PORT, LOCALSEND_DESTINATION";

fn main() -> anyhow::Result<()> {
    let args = Args::parse();
    tokio::runtime::Runtime::new()?.block_on(app::run(args))
}

#[cfg(test)]
mod tests {
    use super::{Args, Command};
    use clap::Parser;
    use std::path::PathBuf;

    #[test]
    fn accepts_mixed_send_paths() {
        let args = Args::try_parse_from(["localsend-cli", "send", "one.txt", "two.txt", "backup"])
            .unwrap();

        let Some(Command::Send { to, paths, .. }) = args.command else {
            panic!("expected the send command");
        };
        assert_eq!(to, None);
        assert_eq!(
            paths,
            vec![
                PathBuf::from("one.txt"),
                PathBuf::from("two.txt"),
                PathBuf::from("backup"),
            ]
        );
    }

    #[test]
    fn accepts_a_destination_alias() {
        let args =
            Args::try_parse_from(["localsend-cli", "send", "--to", "Cute Tomato", "one.txt"])
                .unwrap();

        let Some(Command::Send { to, paths, .. }) = args.command else {
            panic!("expected the send command");
        };
        assert_eq!(to.as_deref(), Some("Cute Tomato"));
        assert_eq!(paths, vec![PathBuf::from("one.txt")]);
    }

    #[test]
    fn accepts_a_destination_ip() {
        let args =
            Args::try_parse_from(["localsend-cli", "send", "--to", "192.168.27.26", "one.txt"])
                .unwrap();

        let Some(Command::Send { to, paths, .. }) = args.command else {
            panic!("expected the send command");
        };
        assert_eq!(to.as_deref(), Some("192.168.27.26"));
        assert_eq!(paths, vec![PathBuf::from("one.txt")]);
    }

    #[test]
    fn requires_at_least_one_send_path() {
        assert!(Args::try_parse_from(["localsend-cli", "send"]).is_err());
    }

    #[test]
    fn accepts_a_text_message() {
        let args =
            Args::try_parse_from(["localsend-cli", "send", "--to", "Phone", "--text", "hello"])
                .unwrap();

        let Some(Command::Send { to, text, paths }) = args.command else {
            panic!("expected the send command");
        };
        assert_eq!(to.as_deref(), Some("Phone"));
        assert_eq!(text.as_deref(), Some("hello"));
        assert!(paths.is_empty());
    }

    #[test]
    fn rejects_text_together_with_paths() {
        assert!(
            Args::try_parse_from([
                "localsend-cli",
                "send",
                "--to",
                "Phone",
                "--text",
                "hello",
                "one.txt"
            ])
            .is_err()
        );
    }

    #[test]
    fn requires_a_destination_for_text() {
        assert!(Args::try_parse_from(["localsend-cli", "send", "--text", "hello"]).is_err());
    }

    #[test]
    fn accepts_quickshare_receive() {
        let args =
            Args::try_parse_from(["localsend-cli", "quickshare", "receive", "--yes"]).unwrap();

        let Some(Command::QuickShare { command }) = args.command else {
            panic!("expected the quickshare command");
        };
        assert!(matches!(
            command,
            crate::QuickShareCommand::Receive {
                port: 53318,
                device_type: crate::DeviceType::Laptop,
                yes: true
            }
        ));
    }

    #[test]
    fn accepts_quickshare_send_by_alias_and_address() {
        let args = Args::try_parse_from([
            "localsend-cli",
            "quickshare",
            "send",
            "--to",
            "Pixel",
            "--address",
            "192.168.1.5:53318",
            "one.txt",
        ])
        .unwrap();

        let Some(Command::QuickShare { command }) = args.command else {
            panic!("expected the quickshare command");
        };
        let crate::QuickShareCommand::Send {
            to, address, paths, ..
        } = command
        else {
            panic!("expected the send subcommand");
        };
        assert_eq!(to.as_deref(), Some("Pixel"));
        assert_eq!(address.as_deref(), Some("192.168.1.5:53318"));
        assert_eq!(paths, vec![PathBuf::from("one.txt")]);
    }

    #[test]
    fn quickshare_send_requires_paths_or_text() {
        assert!(
            Args::try_parse_from(["localsend-cli", "quickshare", "send", "--to", "Pixel"]).is_err()
        );
    }

    #[test]
    fn accepts_interactive_mode_without_a_command() {
        let args = Args::try_parse_from(["localsend-cli"]).unwrap();

        assert!(args.command.is_none());
    }
}
