use ratatui::{
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};

use crate::app::App;

const INK: Color = Color::Rgb(22, 32, 38);
const PAPER: Color = Color::Rgb(239, 242, 235);
const MINT: Color = Color::Rgb(124, 219, 180);
const AMBER: Color = Color::Rgb(242, 184, 75);
const MUTED: Color = Color::Rgb(145, 161, 162);

pub fn draw(frame: &mut Frame<'_>, app: &App) {
    // Ratatui draws into a borrowed frame. The lifetime `'_' is inferred, so
    // this function does not need to own the terminal or application state.
    frame.render_widget(
        Block::default().style(Style::default().bg(INK)),
        frame.area(),
    );
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(3),
            Constraint::Length(2),
        ])
        .split(frame.area());

    let header = Paragraph::new(Line::from(vec![
        Span::styled(
            " RUST RADIO ",
            Style::default()
                .fg(INK)
                .bg(MINT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "  by Jacek Kowalczyk",
            Style::default().fg(PAPER).add_modifier(Modifier::BOLD),
        ),
    ]))
    .block(
        Block::default()
            .borders(Borders::BOTTOM)
            .border_style(Style::default().fg(MUTED)),
    );
    frame.render_widget(header, layout[0]);

    // Layout constraints divide the available terminal area into rows, then
    // the main content row into a tuner panel and station list.
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(layout[1]);

    // `Option::map` transforms Some(index) into a station name; unwrap_or
    // supplies display text for None without needing a separate if statement.
    let current_name = app
        .current_station
        .map(|index| app.config.stations[index].name.as_str())
        .unwrap_or("Nothing tuned");
    let state = if app.is_playing { "ON AIR" } else { "STOPPED" };
    let state_color = if app.is_playing { MINT } else { AMBER };
    // Widgets own their display text/styles for this draw pass. `Span`s let
    // adjacent pieces of one line have different colors and emphasis.
    let now_playing = Paragraph::new(vec![
        Line::from(Span::styled(
            "NOW PLAYING",
            Style::default().fg(MUTED).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            current_name,
            Style::default().fg(PAPER).add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                format!(" {state} "),
                Style::default()
                    .fg(INK)
                    .bg(state_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("   VOL {:>3}%", app.player.volume()),
                Style::default().fg(AMBER),
            ),
            Span::styled(
                format!("   ENGINE {}", app.player.backend_name()),
                Style::default().fg(MINT).add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        Line::from(Span::styled(&app.status, Style::default().fg(MUTED))),
    ])
    .block(
        Block::default()
            .title(" TUNER ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(MINT))
            .style(Style::default().bg(INK)),
    );
    frame.render_widget(now_playing, columns[0]);

    // `iter` borrows the station list, and `map` converts each borrowed Station
    // into a row. The `'_` lifetime tells Rust these rows borrow station text.
    let stations: Vec<ListItem<'_>> = app
        .config
        .stations
        .iter()
        .map(|station| {
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{:<9}", station.icon),
                    Style::default().fg(AMBER).add_modifier(Modifier::BOLD),
                ),
                Span::styled(&station.name, Style::default().fg(PAPER)),
            ]))
        })
        .collect();
    let station_list = List::new(stations)
        .block(
            Block::default()
                .title(" STATIONS ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        )
        .highlight_style(
            Style::default()
                .fg(INK)
                .bg(MINT)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("› ");
    let mut list_state = ListState::default().with_selected(Some(app.selected));
    frame.render_stateful_widget(station_list, columns[1], &mut list_state);

    let command = Paragraph::new(app.command.as_str())
        .style(Style::default().fg(AMBER))
        .block(
            Block::default()
                .title(" COMMAND ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(AMBER)),
        );
    frame.render_widget(command, layout[2]);

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(
            " ↑↓ ",
            Style::default().fg(MINT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("tune  ", Style::default().fg(PAPER)),
        Span::styled(
            "Enter ",
            Style::default().fg(MINT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("play  ", Style::default().fg(PAPER)),
        Span::styled(
            "Ctrl+S/P ",
            Style::default().fg(MINT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("stop/resume  ", Style::default().fg(PAPER)),
        Span::styled(
            "Ctrl/Cmd+Shift ↑/↓ ",
            Style::default().fg(MINT).add_modifier(Modifier::BOLD),
        ),
        Span::styled("volume  ", Style::default().fg(PAPER)),
        Span::styled("q ", Style::default().fg(MINT).add_modifier(Modifier::BOLD)),
        Span::styled("quit", Style::default().fg(PAPER)),
    ]))
    .style(Style::default().bg(INK));
    frame.render_widget(footer, layout[3]);
}
