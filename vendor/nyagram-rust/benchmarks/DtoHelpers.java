import com.fasterxml.jackson.databind.*;
import pro.kaleert.nyagram.api.objects.*;
import pro.kaleert.nyagram.api.objects.message.Message;
import pro.kaleert.nyagram.api.objects.chat.Chat;
import pro.kaleert.nyagram.api.objects.payments.Invoice;
import java.nio.file.*;
import java.util.*;

/** Deterministic DTO behavior reference; no client, bot token or network calls. */
public class DtoHelpers {
    private static Map<String,Object> result(Object... values) {
        var map=new LinkedHashMap<String,Object>();
        for(int i=0;i<values.length;i+=2)map.put((String)values[i],values[i+1]);
        return map;
    }
    public static void main(String[] args) throws Exception {
        var mapper=new ObjectMapper();var cases=mapper.readTree(Files.readString(Path.of(args[0])));
        for(var row:cases) {
            var p=row.get("payload");Object output=switch(row.get("type").asText()) {
                case "document" -> {var v=mapper.treeToValue(p,Document.class);yield result("archive",v.isArchive(),"pdf",v.isPdf(),"image",v.isImage());}
                case "audio" -> {var v=mapper.treeToValue(p,Audio.class);yield result("name",v.getDisplayName(),"mp3",v.isMp3(),"duration",v.getFormattedDuration());}
                case "video" -> {var v=mapper.treeToValue(p,Video.class);yield result("square",v.isSquare(),"vertical",v.isVertical(),"horizontal",v.isHorizontal(),"ratio",v.getAspectRatio());}
                case "contact" -> {var v=mapper.treeToValue(p,Contact.class);yield result("name",v.getFullName(),"link",v.getTelegramLink(),"user",v.isAssociatedWithUser());}
                case "dice" -> {var v=mapper.treeToValue(p,Dice.class);yield result("jackpot",v.isJackpot(),"min",v.isMin());}
                case "user" -> {var v=mapper.treeToValue(p,User.class);yield result("name",v.getFullName(),"mention",v.getMention(),"html",v.getHtmlLink(),"bot",v.checkIsBot(),"premium",v.checkIsPremium());}
                case "chat" -> {var v=mapper.treeToValue(p,Chat.class);yield result("name",v.getDisplayName(),"private",v.isPrivate(),"group",v.isGroup(),"regular",v.isGroupChat(),"supergroup",v.isSuperGroupChat(),"channel",v.isChannel());}
                case "message" -> {var v=mapper.treeToValue(p,Message.class);yield result("text",v.getTextOrCaption(),"has_text",v.hasText(),"has_caption",v.hasCaption(),"photo",v.hasPhoto(),"media",v.hasMedia(),"command",v.getCommand(),"args",v.getCommandArgs(),"best",v.getBestPhotoId(),"file",v.getPrimaryFileId(),"content",v.getContentType(),"sender",v.getSenderDisplayName(),"mention",v.getSenderMention());}
                case "invoice" -> {var v=mapper.treeToValue(p,Invoice.class);yield result("amount",v.getRealAmount(),"stars",v.isStars());}
                case "webhook" -> {var v=mapper.treeToValue(p,WebhookInfo.class);yield result("set",v.isSet());}
                default -> throw new IllegalArgumentException("Unknown fixture type");
            };
            ((com.fasterxml.jackson.databind.node.ObjectNode)row).set("expected",mapper.valueToTree(output));
        }
        System.out.println(mapper.writerWithDefaultPrettyPrinter().writeValueAsString(cases));
    }
}
