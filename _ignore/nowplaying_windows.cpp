#include "nowplaying.h"

using namespace winrt;
using namespace Windows::Media::Control;
using namespace Windows::Foundation;

static auto manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().get();

// int main()
// {
//     winrt::init_apartment();

//     auto session = manager.GetCurrentSession();
//     auto info = session.GetPlaybackInfo();
//     auto status = info.PlaybackStatus();
//     auto metadata = session.TryGetMediaPropertiesAsync().get();
//     std::cout << int(status) << std::endl;
//     std::wcout << metadata.Artist().c_str() << std::endl;
// }
void registerNowplaying(void) {
    winrt::init_apartment();
}

void PlayPause(void) {
    GlobalSystemMediaTransportControlsSession session = manager.GetCurrentSession();
    session.TryTogglePlayPauseAsync().get();
}
