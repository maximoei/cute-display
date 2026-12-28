use app::image::OWN_DIRECTORY;
use drivers::esp_firmware_slots;
use drivers::esp_http::EspHttpsClient;
use drivers::udp_socket::StdUdpClient;
use hal::Fault;

use firmware::app_image;
use firmware::board::Board;

firmware::image_description!();

fn main() -> Result<(), Fault> {
    app_image::start_logging("Cute Display");
    esp_firmware_slots::go_back_if_it_crashed();
    let run = Board::bring_up().and_then(|board| app_image::run(board, OWN_DIRECTORY, EspHttpsClient, StdUdpClient));
    let Err(fault) = run;
    esp_firmware_slots::go_back(&fault.to_string());
    Err(fault)
}
