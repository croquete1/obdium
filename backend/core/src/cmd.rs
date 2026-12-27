use serde::{Deserialize, Serialize};

/// The type of command to send via OBD
#[derive(Clone, Copy, Serialize, Deserialize, Debug, Eq, Hash, PartialEq, Default)]
pub(crate) enum CommandType {
    /// Regular PID command, e.g 010C
    PIDCommand,
    /// An ELM AT command, e.g ATZ
    ATCommand,
    /// A OBD service query, e.g 09
    ServiceQuery,
    /// An arbitrary message that doesn't fall into any other specific command category
    /// e.g, this is used for Mode 22 PIDs because PIds are strictly 4 characters (the service # and PID #), but
    /// an arbitrary command payload can be any length, useful for 6 character mode 22 pids (22xxyy)
    Arbitrary,
    /// Only constructed from the next validated Mode 02 step.
    #[serde(skip)]
    FreezeFrameRead,
    #[default]
    Default,
}

/// The main Command abstraction layer to send over and use with the `OBD` struct
#[derive(Debug, Default)]
pub struct Command {
    command_type: CommandType,
    /// If command_type is PIDCommand, contains the 4 character PID
    pid_command: [u8; 4],
    /// If command_type is ATCommand, contains the ATxx command
    at_command: &'static [u8],
    /// If command_type is ServiceQuery, contans the 2 character service #/mode #
    svc_command: [u8; 2],
    /// Wire bytes for arbitrary messages and typed freeze-frame reads.
    arbitrary_message: String,
}

impl Command {
    /// Create a new generic PID command and returns the `Command``
    /// struct with command_type: PIDCommand.
    ///
    /// `command` - The 4 character PID command, e.g: 010C (Engine RPM PID)
    pub fn new_pid(command: &[u8; 4]) -> Self {
        Self {
            command_type: CommandType::PIDCommand,
            pid_command: *command,
            ..Default::default()
        }
    }

    /// Create a new AT ELM command and returns the `Command`
    /// struct with command_type: ATCommand.
    ///
    /// `at_command` - The variable length AT command, e.g: ATZ
    pub fn new_at(at_command: &'static [u8]) -> Self {
        Self {
            command_type: CommandType::ATCommand,
            at_command,
            ..Default::default()
        }
    }

    /// Create a new service query command and returns the `Command`
    /// struct with command_type: ServiceQuqery.
    ///
    /// `svc_command` - The 2 character number of the service/mode to query, e.g 09
    pub fn new_svc(svc_command: &[u8; 2]) -> Self {
        Self {
            command_type: CommandType::ServiceQuery,
            svc_command: *svc_command,
            ..Default::default()
        }
    }

    /// Create a new arbitrary command and returns the `Command`
    /// struct with command_type: Arbitrary
    ///
    /// `arbitrary_msg` - The string to store in the `arbitrary_message` field of the command
    pub fn new_arb(arbitrary_msg: &str) -> Self {
        Self {
            command_type: CommandType::Arbitrary,
            arbitrary_message: arbitrary_msg.to_owned(),
            ..Default::default()
        }
    }

    pub(crate) fn new_frame(request: &crate::freeze_frame::FrameRequest) -> Self {
        Self {
            command_type: CommandType::FreezeFrameRead,
            arbitrary_message: request.command(),
            ..Default::default()
        }
    }

    /// Create a fixed-shape readDataByIdentifier request for one user-selected DID.
    /// The caller cannot supply a service number or raw adapter command.
    pub fn new_mode22(did: u16) -> Self {
        Self::new_arb(&format!("22{did:04X}"))
    }

    /// Create a fixed-shape standard Mode 01 request for one user-selected PID.
    pub fn new_mode01(pid: u8) -> Self {
        Self::new_pid(&[b'0', b'1', hex_digit(pid >> 4), hex_digit(pid & 0x0F)])
    }

    /// If this command is of command_type PIDCommand or Default,
    /// set the underlying pid_command field to `command`
    pub fn set_pid(&mut self, command: &[u8; 4]) {
        if self.command_type == CommandType::Default {
            self.command_type = CommandType::PIDCommand;
        }

        if self.command_type != CommandType::PIDCommand {
            return;
        }

        self.pid_command = command.to_owned();
        self.at_command = &[];
    }

    /// If this command is of command_type ATCommand or Default,
    /// set the underlying at_command field to `command`
    pub fn set_at(&mut self, at_command: &'static [u8]) -> bool {
        if self.command_type == CommandType::Default {
            self.command_type = CommandType::ATCommand;
        }

        if self.command_type != CommandType::ATCommand {
            return false;
        }

        if at_command.len() < 3 {
            println!("at_command to set is invalid. length less than 3.");
            return false;
        }

        self.pid_command = [0u8; 4];
        self.at_command = at_command;
        true
    }

    /// If this command is of command_type ServiceQuery or Default,
    /// set the underlying svc_command field to `command`
    pub fn set_svc(&mut self, command: &[u8; 2]) {
        if self.command_type == CommandType::Default {
            self.command_type = CommandType::ServiceQuery;
        }

        if self.command_type != CommandType::ServiceQuery {
            return;
        }
        self.svc_command = *command;
    }

    /// Get the underlying `pid_command` field.
    /// Note: Ensure this command's command_type is PIDCommand to ensure you get
    /// the data you're looking for.
    pub fn get_pid(&self) -> [u8; 4] {
        self.pid_command
    }

    /// Get the underlying `at_command` field.
    /// Note: Ensure this command's command_type is ATCommand to ensure you get
    /// the data you're looking for.
    pub fn get_at(&self) -> &[u8] {
        self.at_command
    }

    /// Get the underlying `svc_command` field.
    /// Note: Ensure this command's command_type is ServiceQuery mand to ensure you get
    /// the data you're looking for.
    pub fn get_svc(&self) -> [u8; 2] {
        self.svc_command
    }

    /// Get the underlying `arbitrary_message` field.
    /// Note: Ensure this command's command_type is Arbitrary to ensure you get
    /// the data you're looking for.
    pub fn get_msg(&self) -> String {
        self.arbitrary_message.clone()
    }

    /// Get the underlying, active command content as a string.
    /// Regardless of the command_type, this function will return the correct populated command field content
    /// as a string.
    /// This is the simplest and most correct way to get a `Command` struct's "command"
    pub fn as_string(&self) -> String {
        String::from_utf8_lossy(self.as_slice()).into_owned()
    }

    /// Get the occupied command field content as a Vector of bytes.
    /// e.g: if at_command is in use, return it as Vec<u8>
    pub fn as_bytes(&self) -> Vec<u8> {
        self.as_slice().to_vec()
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        match self.command_type() {
            CommandType::PIDCommand => &self.pid_command,
            CommandType::ATCommand => self.at_command,
            CommandType::ServiceQuery => &self.svc_command,
            CommandType::Arbitrary | CommandType::FreezeFrameRead => {
                self.arbitrary_message.as_bytes()
            }
            CommandType::Default => &[],
        }
    }

    /// Fixed read formats. Each client can restrict the accepted modes further.
    pub fn is_parameter_read(bytes: &[u8]) -> bool {
        match bytes {
            [b'0', b'1' | b'9', _, _] | [b'2', b'2', _, _, _, _] => {
                bytes[2..].iter().all(u8::is_ascii_hexdigit)
            }
            _ => false,
        }
    }

    /// Check the final bytes, including values replaced through a setter.
    /// Generic commands cannot reconfigure the adapter.
    pub(crate) fn allowed_for_dispatch(&self) -> bool {
        let bytes = self.as_slice();
        match self.command_type {
            CommandType::PIDCommand => Self::is_parameter_read(bytes),
            CommandType::ServiceQuery => matches!(bytes, b"03" | b"06" | b"07" | b"0A"),
            CommandType::ATCommand => matches!(
                bytes,
                b"ATI"
                    | b"ATZ"
                    | b"ATE0"
                    | b"ATL0"
                    | b"ATH1"
                    | b"AT DP"
                    | b"AT DPN"
                    | [b'A', b'T', b'S', b'P', b'0'..=b'9']
            ),
            CommandType::Arbitrary => {
                Self::is_parameter_read(bytes) || matches!(bytes, b"ATI" | b"03" | b"07" | b"0A")
            }
            CommandType::FreezeFrameRead => matches!(
                bytes,
                b"020000"
                    | b"020200"
                    | b"020400"
                    | b"020500"
                    | b"020C00"
                    | b"020D00"
                    | b"020F00"
                    | b"021100"
            ),
            CommandType::Default => false,
        }
    }

    /// Get the type of this command
    pub(crate) fn command_type(&self) -> &CommandType {
        &self.command_type
    }
}

fn hex_digit(value: u8) -> u8 {
    let value = value & 0x0F;
    if value <= 9 {
        b'0' + value
    } else {
        b'A' + (value - 10)
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, CommandType};

    #[test]
    fn only_a_typed_frame_zero_request_can_cross_the_dispatch_boundary() {
        use crate::freeze_frame::FrameRequest;
        use crate::pid_support::Pid00Inventory;

        let inventory =
            Pid00Inventory::from_offline_automatic_probe("A6", "7E8 06 41 00 00 00 00 00").unwrap();
        let request = FrameRequest::from_probe(&inventory, None).unwrap();
        let mut typed = Command::new_frame(&request);
        assert_eq!(typed.as_slice(), b"020000");
        assert!(typed.allowed_for_dispatch());
        assert!(serde_json::to_string(typed.command_type()).is_err());
        assert!(serde_json::from_str::<CommandType>(r#""FreezeFrameRead""#).is_err());
        for command in [
            "020000", "020200", "020400", "020500", "020C00", "020D00", "020F00", "021100",
        ] {
            typed.arbitrary_message = command.into();
            assert!(typed.allowed_for_dispatch());
            assert!(!Command::is_parameter_read(command.as_bytes()));
            assert!(!Command::new_arb(command).allowed_for_dispatch());
        }
        for invalid in [
            "0200",
            "020201",
            "020B00",
            "021000",
            "020d00",
            "020100",
            "020D00\r04",
            "04",
            "08",
            "22F40D",
            "ATZ",
            "",
        ] {
            typed.arbitrary_message = invalid.into();
            assert!(!typed.allowed_for_dispatch());
        }
        assert!(!Command::new_pid(b"020C").allowed_for_dispatch());
        assert!(!Command::new_svc(b"02").allowed_for_dispatch());
    }

    #[test]
    fn mode22_command_contains_only_service_and_fixed_width_did() {
        let command = Command::new_mode22(0xF40D);

        assert_eq!(command.command_type(), &CommandType::Arbitrary);
        assert_eq!(command.as_string(), "22F40D");
    }

    #[test]
    fn mode01_command_contains_only_service_and_fixed_width_pid() {
        assert_eq!(Command::new_mode01(0x0C).as_string(), "010C");
        assert_eq!(Command::new_mode01(0xFF).as_string(), "01FF");
    }

    #[test]
    fn allowlist_checks_final_bytes_and_distinguishes_adapter_setup() {
        let mut service = Command::new_svc(b"03");
        assert!(service.allowed_for_dispatch());
        service.set_svc(b"04");
        assert!(!service.allowed_for_dispatch());
        let mut pid = Command::new_pid(b"0902");
        assert!(pid.allowed_for_dispatch());
        pid.set_pid(b"01\xFF\x80");
        assert!(!pid.allowed_for_dispatch());
        assert_eq!(pid.as_string(), "01\u{fffd}\u{fffd}");
        for read in ["010c", "0902", "03", "07", "0A", "ATI", "22F40d"] {
            assert!(Command::new_arb(read).allowed_for_dispatch());
        }
        for setup in [
            "ATZ", "ATE0", "ATL0", "ATH1", "ATSP0", "ATSP9", "AT DP", "AT DPN",
        ] {
            assert!(Command::new_at(setup.as_bytes()).allowed_for_dispatch());
            assert!(!Command::new_arb(setup).allowed_for_dispatch());
        }
        let mut setup = Command::new_at(b"ATI");
        assert!(setup.set_at(b"ATSPX"));
        assert!(!setup.allowed_for_dispatch());
    }
}
