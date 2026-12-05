//! Server startup printing initialisation
//! Provides public functions to be used for neat and pretty output during server startup.
//! Including the ASCII banner, step-by-step progress logging, and timing information.

use colored::*;
use std::thread;
use std::time::{Duration, Instant};

/// Display the ASCII art banner
///
/// Prints a centered, coloured ASCII art banner.
/// The banner is used at the very start of initialising the server to give it a unique and identifiable look in the terminal.
/// The ASCII art is generated from https://patorjk.com/software/taag/#p=display
///
/// # Example
/// ```
/// use quorum_core::startup::print_banner;
///
/// print_banner();
/// ```
pub fn print_banner() {
    println!("{}", "═".repeat(75).cyan());
    //ASCII art generated with https://patorjk.com/software/taag/#p=display
    println!(
        r#"
     ██████
   ███░░░░███
  ███    ░░███ █████ ████  ██████  ████████  █████ ████ █████████████
 ░███     ░███░░███ ░███  ███░░███░░███░░███░░███ ░███ ░░███░░███░░███
 ░███   ██░███ ░███ ░███ ░███ ░███ ░███ ░░░  ░███ ░███  ░███ ░███ ░███
 ░░███ ░░████  ░███ ░███ ░███ ░███ ░███      ░███ ░███  ░███ ░███ ░███
  ░░░██████░██ ░░████████░░██████  █████     ░░████████ █████░███ █████
    ░░░░░░ ░░   ░░░░░░░░  ░░░░░░  ░░░░░       ░░░░░░░░ ░░░░░ ░░░ ░░░░░
    "#
    );
    println!("{}", "═".repeat(75).cyan());

    if rand::random::<u8>().is_multiple_of(100) {
        println!();
        println!("{}", "Greetings, Professor Falken.".cyan().bold());
        println!();
    }
}

/// Display the "Initialising..." startup message
///
/// Displays the text in bold yellow text waiting 300ms before continuing.
///
/// # Example
/// ```
/// use quorum_core::startup::print_initializing;
///
/// print_initializing();
/// ```
pub fn print_initializing() {
    println!("\n{}", "Initializing...".yellow().bold());

    if !cfg!(debug_assertions) {
        thread::sleep(Duration::from_millis(300));
    }
}

/// Display a single initialisation step with status and timing
///
/// Prints a formatted line showing a step name, success/failure status,
/// and elapsed tim in milliseconds.
///
/// # Arguments
/// * `step` - A string describing the initialisation step being performed.
/// * `success` - A boolean indicating whether the step succeeded (true) or failed (false).
/// * `duration_ms` - The time taken to complete the step, in milliseconds.
///
/// # Example
/// ```
/// use quorum_core::startup::{create_timer, elapsed, print_step};
///
/// let timer = create_timer();
/// print_step("Initializing database", true, elapsed(timer));
/// ```
pub fn print_step(step: &str, success: bool, duration: Duration) {
    let status = if success { "✓".green() } else { "✗".red() };
    let timing = format!("({:?})", duration).dimmed();
    println!("{}{} {} {}", "  ├─ ".blue(), step.white(), status, timing);

    if !cfg!(debug_assertions) {
        thread::sleep(Duration::from_millis(300));
    }
}

/// Display the final initialisation step with status and timing
///
/// Similar to `print_step` but uses a different end tree character.
///
/// # Arguments
/// * `step` - A string describing the final initialisation step being performed.
/// * `success` - A boolean indicating whether the step succeeded (true) or failed (false).
/// * `duration_ms` - The time taken to complete the step, in milliseconds.
///
/// # Example
/// ```
/// use quorum_core::startup::{create_timer, elapsed, print_final_step};
///
/// let timer = create_timer();
/// print_final_step("Starting server", true, elapsed(timer));
/// ```
pub fn print_final_step(step: &str, success: bool, duration: Duration) {
    let status = if success { "✓".green() } else { "✗".red() };
    let timing = format!("({:?})", duration).dimmed();
    println!("{}{} {} {}", "  └─ ".blue(), step.white(), status, timing);

    if !cfg!(debug_assertions) {
        thread::sleep(Duration::from_millis(300));
    }
}

/// Display the final "Server ready" message with the server URL
///
/// Prints a formatted message indicating that the server is ready, including the URL from config.
/// The URL is displayed in green and bold for emphasis, and a note about stopping the server is shown in dimmed text.
///
/// # Arguments
/// * `server_url` - The full URL the server is reachable on, from config.
///
/// # Example
/// ```
/// use quorum_core::startup::print_ready;
///
/// print_ready("http://127.0.0.1:3000");
/// ```
pub fn print_ready(server_url: &str) {
    println!(
        "\n{}",
        format!("Server ready at {}", server_url).green().bold()
    );
    println!(
        "{}",
        "Use command \"server:login\" to get authentication to restricted commands.".dimmed()
    );
}

/// Create a timer for measuring elapsed time
///
/// # Returns
/// An `Instant` representing the current time, which can be used to measure elapsed time for initialisation steps.
///
/// # Example
/// ```
/// use quorum_core::startup::{create_timer, elapsed};
///
/// let timer = create_timer();
/// let elapsed_time = elapsed(timer);
/// println!("Step completed in {:?}", elapsed_time);
/// ```
pub fn create_timer() -> Instant {
    Instant::now()
}

/// Calculate elapsed time as a `Duration` from a given timer
///
/// # Arguments
/// * `timer` - An `Instant` representing the start time of an operation.
///
/// # Returns
/// The elapsed time as a `Duration`.
///
/// # Example
/// ```
/// use quorum_core::startup::{create_timer, elapsed};
///
/// let timer = create_timer();
/// let duration = elapsed(timer);
/// println!("Operation completed in {:?}", duration);
/// ```
pub fn elapsed(timer: Instant) -> Duration {
    timer.elapsed()
}
