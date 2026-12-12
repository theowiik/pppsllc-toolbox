# What the packaging scripts need to know about each app. Sourced, not run:
#   . packaging/apps.sh; app_info pppsllc-mozart
# sets $name (what people see), $comment, $categories (freedesktop) and $mac_category.
# shellcheck shell=bash disable=SC2034
app_info() {
    case $1 in
        pppsllc-mozart)
            name="PPPSLLC Mozart"
            comment="Make music: beats and songs from drums, synths and samples"
            categories="AudioVideo;Audio;Midi;"
            mac_category=music
            ;;
        pppsllc-kubrick)
            name="PPPSLLC Kubrick"
            comment="Cut videos together: timeline, transitions, titles, keyframes, export"
            categories="AudioVideo;Video;AudioVideoEditing;"
            mac_category=video
            ;;
        *)
            echo "error: unknown app $1 (pppsllc-mozart or pppsllc-kubrick)" >&2
            exit 1
            ;;
    esac
}

# Whether the app links FFmpeg, whose libraries then travel with it.
uses_ffmpeg() {
    [[ $1 == pppsllc-kubrick ]]
}

# The README.txt that goes into the downloads, with the app's names filled in.
readme() {
    sed -e "s/@NAME@/$name/g" -e "s/@APP@/$1/g" packaging/README-release.txt
}
