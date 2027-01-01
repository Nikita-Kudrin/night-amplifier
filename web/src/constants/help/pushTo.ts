/** Help for the GoTo / Push-To panel and its sections. */
export const PUSH_TO_HELP = {
    push_to_without_optics:
        'Without the focal length and the sensor pixel size, finding where the telescope points is slower and fails more often.',
    push_to_missing:
        'Push-To is part of the free Night Amplifier download. This build was made from the public source code, which does not include it.',
    telescope_goto_pro:
        'With Night Amplifier Pro, a motorised mount with an INDI driver goes to the target by itself, and plate solving corrects its aim. Without it, follow the arrow by hand.',
    telescope_mount:
        'A motorised mount with an INDI driver. Once it is connected, choosing a target sends it there, and plate solving corrects its aim. Without one, follow the arrow by hand.',
    telescope_port:
        'How the machine running the INDI server reaches the mount: a USB or serial port such as /dev/ttyUSB0, or the address of a mount on Wi-Fi or Ethernet.',
    telescope_site:
        'The mount needs its location to know what is above the horizon. Its driver remembers it.',
    telescope_sync:
        'After the first picture, tell the mount where it really points. Later GoTos then land closer. Off: the mount\'s own alignment is left alone and only the aim is corrected.',
    telescope_min_altitude: 'The telescope is not sent to targets lower than this.',
    telescope_focal_length: 'The focal length of your telescope in millimeters.',
    telescope_camera_sensor:
        'Select your camera from the database or enter pixel size manually. You can also auto-fill from the connected camera.',
    telescope_barlow:
        'Barlow/reducer coefficient. 1.0 = no barlow/reducer. Values > 1.0 for barlows (e.g. 2.0 for 2x barlow). Values < 1.0 for reducers (e.g. 0.63 for a 0.63x reducer).',
    telescope_fov:
        'Calculated Field of View based on your telescope and camera parameters. Sent to the plate solver for faster solving.',
}
