use super::{CliError, Command, error};

pub(super) fn parse(
    text: &str,
    commands: &[Command],
    selected: usize,
) -> Result<Vec<Vec<String>>, CliError> {
    let mut values = commands
        .iter()
        .map(|command| vec![Vec::new(); command.parameters.len()])
        .collect::<Vec<_>>();
    let mut section = (commands.len() == 1 && commands[0].name.is_empty()).then_some(0);
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let invalid = |reason| error(format!("config line {}: {reason}", number + 1));
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|line| line.strip_suffix(']'))
        {
            section = Some(
                commands
                    .iter()
                    .position(|command| command.name == name.trim() && !command.name.is_empty())
                    .ok_or_else(|| invalid("unknown command section"))?,
            );
            continue;
        }
        let command = section.ok_or_else(|| invalid("expected a [command] section"))?;
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| invalid("expected option=value"))?;
        let key = key.trim();
        let (index, parameter) = commands[command]
            .parameters
            .iter()
            .enumerate()
            .find(|(_, param)| param.option && param.name == key)
            .ok_or_else(|| invalid("unknown option"))?;
        let slot = &mut values[command][index];
        if !parameter.repeat && !slot.is_empty() {
            return Err(invalid("option is duplicated"));
        }
        slot.push(value.trim().to_owned());
    }
    Ok(std::mem::take(&mut values[selected]))
}
