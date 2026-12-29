import notesIcon from "../assets/apps/notes.png";
import remindersIcon from "../assets/apps/reminders.png";
import calendarIcon from "../assets/apps/calendar.png";
import contactsIcon from "../assets/apps/contacts.png";
import driveIcon from "../assets/apps/drive.png";
import photosIcon from "../assets/apps/photos.png";

/** Each service's own icon, as Settings shows the apps elsewhere: what a connection touches,
 *  told at a glance in its rows, its Activity and its card. */
export const SERVICE_ICONS: Record<string, string> = {
  notes: notesIcon,
  reminders: remindersIcon,
  calendar: calendarIcon,
  contacts: contactsIcon,
  drive: driveIcon,
  photos: photosIcon,
};
